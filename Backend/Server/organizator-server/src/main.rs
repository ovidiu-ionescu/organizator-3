use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Form, Json};
use serde_json::json;
use axum_prometheus::PrometheusMetricLayer;

use axum::{Router, routing::get};
use lib_axum_organizator::app_error::AppError;
use lib_axum_organizator::declare_api_doc;
use lib_axum_organizator::postgres::{self, DbConn};
use lib_axum_organizator::security::authorization_middleware::{
    RequireAdmin, authorization_middleware,
};
use lib_axum_organizator::security::jot::{Jot, User};
use lib_axum_organizator::settings::Settings;
use lib_axum_organizator::state::AppState;
use lib_axum_organizator::typedef::{GenericError, HandlerResponse, SQLstr};
use lib_axum_organizator::utoipa_common::CommonError;
use mimalloc::MiMalloc;
use std::collections::HashSet;
use std::sync::{Arc, LazyLock};
use tracing::{debug, info, trace};
use tracing_subscriber::EnvFilter;
use utoipa::{OpenApi, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use utoipa_swagger_ui::SwaggerUi;

mod db;
mod memo_utils;
mod model;
mod response_utils;

use crate::db::QueryType::{Search, Select};
use crate::model::{
    ExplicitPermission, FilePermission, FilestoreFile, FilestoreFileDB, FilestoreResult,
    FilestoreResultWithRequester, GetWriteMemo, GetWriteMemoWithRequester, Memo, MemoFile,
    MemoGroupsWithRequester, MemoHistory, MemoTitle, MemoTitleListWithRequester,
    MemoWithHistory, MemoWithRequester, Requester, UploadResponse, UploadResponseWithRequester,
};
use crate::response_utils::{
    build_json_response, build_simple_json_response, millis_since_epoch, split_and_trim,
    split_title_for_column,
};

#[global_allocator]
static GLOBAL: MiMalloc = MiMalloc;

#[tokio::main]
async fn main() {
    //Setup tracing
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"))
            .add_directive("tokio_postgres::connection=warn".parse().unwrap())
        )
        .init();

    let settings = Settings::new();

    let state = Arc::new(AppState {
        pool: postgres::make_database_pool(settings.postgres.clone()).await,
        jot: Jot::new(&settings.security).await.unwrap(),
        settings: settings.clone(),
    });

    declare_api_doc!();
    info!(
        "Start the metrics listener on {}",
        state.settings.metrics_ip()
    );
    let (prometheus_layer, metrics_handler) = PrometheusMetricLayer::pair();
    let metrics_router = Router::new().route(
        "/metrics",
        get(move || async move { metrics_handler.render() }),
    );
    let metrics_listener = tokio::net::TcpListener::bind(&state.settings.metrics_ip())
        .await
        .unwrap();
    info!(
        "Listening on {} for metrics",
        metrics_listener.local_addr().unwrap()
    );

    let (public_router, mut open_api) = OpenApiRouter::with_openapi(ApiDoc::openapi())
        .with_state(state.clone())
        .split_for_parts();

    let upload_router = OpenApiRouter::with_openapi(ApiDoc::openapi())
        .routes(routes!(upload_handler))
        .route_layer(DefaultBodyLimit::max(512 * 1024 * 1024));

    let (protected_router, protected_api) = OpenApiRouter::with_openapi(ApiDoc::openapi())
        .routes(routes!(get_memo, delete_memo))
        .routes(routes!(get_memo_files))
        .routes(routes!(get_memo_history))
        .routes(routes!(delete_memo_history))
        .routes(routes!(write_memo))
        .routes(routes!(get_memogroups_for_user))
        .routes(routes!(get_memo_titles))
        .routes(routes!(memo_search))
        .routes(routes!(file_auth))
        .routes(routes!(get_explicit_permissions))
        .merge(upload_router)
        .routes(routes!(get_usergroups))
        .routes(routes!(create_user_group))
        .routes(routes!(rename_user_group))
        .routes(routes!(delete_user_group))
        .routes(routes!(add_user_group_member))
        .routes(routes!(remove_user_group_member))
        .routes(routes!(get_memogroups))
        .routes(routes!(create_memo_group))
        .routes(routes!(rename_memo_group))
        .routes(routes!(delete_memo_group))
        .routes(routes!(set_memo_group_access))
        .routes(routes!(revoke_memo_group_access))
        .routes(routes!(set_memo_group_public))
        .routes(routes!(list_odates))
        .routes(routes!(create_odate))
        .routes(routes!(update_odate))
        .routes(routes!(delete_odate))
        .routes(routes!(list_locations))
        .routes(routes!(create_location))
        .routes(routes!(update_location))
        .routes(routes!(delete_location))
        .routes(routes!(list_odate_types))
        .routes(routes!(create_odate_type))
        .routes(routes!(rename_odate_type))
        .routes(routes!(delete_odate_type))
        .routes(routes!(file_list))
        .routes(routes!(get_memo_stats))
        .routes(routes!(get_all_usergroups))
        .with_state(state.clone())
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            authorization_middleware,
        ))
        .split_for_parts();

    // merge the specs
    open_api.merge(protected_api);
    let app = Router::new()
        .merge(public_router)
        .merge(protected_router)
        .fallback(not_found)
        .layer(prometheus_layer)
        .merge(SwaggerUi::new(settings.swagger_path).url("/api-docs/openapi.json", open_api));

    info!("Start the API listener on {}", state.settings.api_ip());
    let listener = tokio::net::TcpListener::bind(&state.settings.api_ip())
        .await
        .unwrap();
    info!("Listening on {} for API", listener.local_addr().unwrap());

    tokio::try_join!(
        axum::serve(metrics_listener, metrics_router),
        axum::serve(listener, app)
    )
    .unwrap();
}

async fn not_found() -> StatusCode {
    StatusCode::NOT_FOUND
}

/// Get a memo by ID. The ID is passed as a path parameter.
#[utoipa::path(
    get,
    path = "/memo/{id}",
    responses(
        (status = 200, description = "Get memo by ID", body = MemoWithRequester),
        CommonError
    ),
    params(
        ("id" = i32, Path, description = "ID of the memo to retrieve")
    ),
    security(("bearer_auth" = []))
)]
async fn get_memo(
    Path(memo_id): Path<i32>,
    State(_state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
) -> HandlerResponse {
    let (memo, requester): (Option<Memo>, Requester) =
        db::get_single(&db_client, requester.id(), &[&memo_id]).await?;

    // A memo that does not exist and a memo the caller has no access to are the same answer on
    // purpose: distinguishing them would let a caller probe which ids exist. The `memo` RLS
    // policy already collapses both into "no row", so this is the only place the two could be
    // told apart, and neither is a server fault.
    match memo {
        Some(memo) => build_json_response((memo, requester)),
        None => Err(AppError::not_found(format!("memo {memo_id} not found"))),
    }
}

/// The files linked to a memo, for the question asked when the memo is deleted.
///
/// Owner only, like the history: a memo shared with the caller may be readable, but its file
/// list belongs to the owner. A memo the caller does not own answers the same 404 as one that
/// does not exist, so ids cannot be probed.
#[utoipa::path(
    get,
    path = "/memo/{id}/files",
    responses(
        (status = 200, description = "The files linked to the memo", body = Object),
        CommonError
    ),
    params(
        ("id" = i32, Path, description = "ID of the memo")
    ),
    security(("bearer_auth" = []))
)]
async fn get_memo_files(
    Path(memo_id): Path<i32>,
    State(_state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
) -> HandlerResponse {
    let (memo, requester): (Option<Memo>, Requester) =
        db::get_single(&db_client, requester.id(), &[&memo_id]).await?;

    let Some(memo) = memo else {
        return Err(AppError::not_found(format!("memo {memo_id} not found")));
    };
    if memo.user.id != requester.id {
        return Err(AppError::not_found(format!("memo {memo_id} not found")));
    }

    let (files, requester): (Vec<MemoFile>, Requester) =
        db::get_multiple(&db_client, requester.username, &[&memo_id], Select).await?;

    Ok(Json(json!({ "files": files, "requester": requester })).into_response())
}

#[derive(serde::Deserialize, Debug)]
struct DeleteMemoQuery {
    /// Whether the files linked to the memo should be deleted with it. Keeping them is the
    /// default, because deleting a memo does not have to mean deleting what was attached to it.
    #[serde(default)]
    delete_files: bool,
}

#[derive(serde::Deserialize, Debug)]
struct DeletedMemoFile {
    id: Uuid,
    filename: Option<String>,
}

#[derive(serde::Deserialize, Debug)]
struct DeleteMemoOutcome {
    outcome: String,
    #[serde(default)]
    files: Vec<DeletedMemoFile>,
}

/// Delete a memo, optionally along with the files linked to it.
///
/// Only the owner may delete, and the files are removed from disk only after the database has
/// removed their rows. Without `delete_files=true` the files are kept and unlinked (the
/// foreign key sets their memo id to NULL); with it, the files still go away with the memo.
#[utoipa::path(
    delete,
    path = "/memo/{id}",
    responses(
        (status = 204, description = "The memo was deleted"),
        (status = 404, description = "No such memo, or not the caller's", body = Object),
        CommonError
    ),
    params(
        ("id" = i32, Path, description = "ID of the memo to delete"),
        ("delete_files" = Option<bool>, Query, description = "Also delete the files linked to the memo")
    ),
    security(("bearer_auth" = []))
)]
async fn delete_memo(
    State(state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
    Path(memo_id): Path<i32>,
    Query(query): Query<DeleteMemoQuery>,
) -> HandlerResponse {
    debug!(
        "Deleting memo {memo_id}, delete_files={}",
        query.delete_files
    );

    let (outcome_json, _requester): (String, Requester) = db::get_json(
        &db_client,
        &requester,
        SQLstr("SELECT memo_delete($1, $2)"),
        &[&memo_id, &query.delete_files],
    )
    .await?;
    let outcome: DeleteMemoOutcome = serde_json::from_str(&outcome_json)?;

    if outcome.outcome != "deleted" {
        return Err(AppError::not_found(format!("memo {memo_id} not found")));
    }

    // The rows are gone, committed; the files on disk follow. A file that is already missing
    // is not an error, and a failure to remove one is logged: the memo and its records are
    // gone, and an orphaned file is what the admin filestore diagnostics reports.
    for file in outcome.files {
        let extension = StdPath::new(file.filename.as_deref().unwrap_or(""))
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("");
        let saved_as = if extension.is_empty() {
            file.id.to_string()
        } else {
            format!("{}.{}", file.id, extension)
        };
        let path = StdPath::new(&state.settings.file_storage.path).join(&saved_as);
        match tokio::fs::remove_file(&path).await {
            Ok(()) => debug!("Removed file {} of memo {memo_id}", path.display()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => info!(
                "Could not remove file {} of deleted memo {memo_id}: {err}",
                path.display()
            ),
        }
    }

    Ok(StatusCode::NO_CONTENT.into_response())
}

/// A memo and every version of it, for the memo's owner.
///
/// The memo is the same object `GET /memo/{id}` answers with. The history is the versions
/// `memo_write` archived before each change, oldest first; the current state is `memo`, not a row
/// of the list.
///
/// Owner only: a memo shared with the caller through a group is theirs to read and not theirs to
/// see the history of. A memo the caller does not own answers the same 404 as one that does not
/// exist — the answer `get_memo` gives for a memo nobody may read, and for the same reason, that
/// telling the two apart lets a caller probe which ids exist.
#[utoipa::path(
    get,
    path = "/memo/{id}/history",
    responses(
        (status = 200, description = "The memo and every version of it before the current one", body = MemoWithHistory),
        CommonError
    ),
    params(
        ("id" = i32, Path, description = "ID of the memo whose history to read")
    ),
    security(("bearer_auth" = []))
)]
async fn get_memo_history(
    Path(memo_id): Path<i32>,
    State(_state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
) -> HandlerResponse {
    let (memo, requester): (Option<Memo>, Requester) =
        db::get_single(&db_client, requester.id(), &[&memo_id]).await?;

    let Some(memo) = memo else {
        return Err(AppError::not_found(format!("memo {memo_id} not found")));
    };

    // The owner, not merely a reader. Checked here as well as in the query, and on purpose: this
    // check does not depend on the SQL being read correctly, and the one in the query does not
    // depend on this handler surviving an edit.
    if memo.user.id != requester.id {
        return Err(AppError::not_found(format!("memo {memo_id} not found")));
    }

    // `requester` is the `Requester` the read handed back by now, not the `User` the middleware
    // put in the request: it carries the username the statement is scoped by.
    let (history, _requester): (Vec<MemoHistory>, Requester) =
        db::get_multiple(&db_client, requester.username, &[&memo_id], Select).await?;

    Ok(Json(json!({
        "memo": memo,
        "history": history,
        "requester": requester,
    }))
    .into_response())
}

/// What `delete_memo_history.sql` reports about the version it tried to remove.
#[derive(serde::Deserialize, Debug)]
struct HistoryDeleteOutcome {
    outcome: String,
}

/// Delete a duplicate version from a memo's history.
///
/// The history id is unique, so it identifies the row without the memo id in the path. Only the
/// memo's owner may do this, and only when the version says exactly what the one before it says,
/// or when it is the latest version and says exactly what the memo itself says now. The memo is
/// not changed: this removes an archived copy, not a state the memo is in. A version that is not a
/// duplicate answers 409; a version the caller cannot see answers the same 404 as one that does
/// not exist.
#[utoipa::path(
    delete,
    path = "/memo/history/{history_id}",
    responses(
        (status = 204, description = "The duplicate version was deleted"),
        (status = 404, description = "No such version, or not the caller's", body = Object),
        (status = 409, description = "The version is not a duplicate any more", body = Object),
        CommonError
    ),
    params(
        ("history_id" = i32, Path, description = "memo_history.id")
    ),
    security(("bearer_auth" = []))
)]
async fn delete_memo_history(
    State(_state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
    Path(history_id): Path<i32>,
) -> HandlerResponse {
    debug!("Deleting duplicate history version {history_id}");

    let (outcome_json, _) = db::get_json(
        &db_client,
        &requester,
        SQLstr(include_str!("sql/delete_memo_history.sql")),
        &[&history_id],
    )
    .await?;

    let outcome: HistoryDeleteOutcome = serde_json::from_str(&outcome_json)?;

    match outcome.outcome.as_str() {
        "removed" => Ok(StatusCode::NO_CONTENT.into_response()),
        "not_duplicate" => Ok(refused(
            StatusCode::CONFLICT,
            "That version is not a duplicate of the one before it or of the current memo"
                .to_string(),
        )),
        _ => Ok(refused(
            StatusCode::NOT_FOUND,
            "No such history version".to_string(),
        )),
    }
}

#[derive(serde::Deserialize, Debug, Clone, ToSchema)]
struct WriteMemoForm {
    memo_id: Option<i32>,
    group_id: Option<i32>,
    text: String,
}

/// Write a memo to the database. The text is split into a title and body at the first newline
/// character.
#[utoipa::path(
    post,
    path = "/memo/",
    responses(
        (status = 200, description = "Write memo", body = GetWriteMemoWithRequester),
        CommonError
    ),
    security(("bearer_auth" = []))
)]
async fn write_memo(
    State(_state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
    // last extractor consumes the body
    Form(form): Form<WriteMemoForm>,
) -> HandlerResponse {
    let (title, body) = split_and_trim(&form.text);
    // The title column holds 255 characters, and a longer first line used to reach it whole: the
    // database refused the write (22001) and the caller was told the server had failed, with the
    // column definition quoted back at it. The line is split instead — the memo keeps every
    // character, because it is read back as its title followed by its body.
    let (title, first_line_overflow) = split_title_for_column(title);
    let body = format!("{first_line_overflow}{body}");
    let now = millis_since_epoch();
    let username = requester.id();

    debug!(
        "Writing memo with id {:?} for {}: title:「{title}」, body:「{body}」, group_id: {:?}, now: {now}",
        form.memo_id, username, form.group_id
    );
    let uuids = memo_utils::extract_uuids(&form.text);
    debug!(
        "Extracted {} UUIDs from memo text: {:?}",
        uuids.len(),
        uuids
    );
    let (memo, requester): (Option<GetWriteMemo>, Requester) = db::get_single(
        &db_client,
        username,
        &[
            &form.memo_id,
            &title,
            &body,
            &now,
            &form.group_id,
            &username,
            &uuids,
        ],
    )
    .await?;

    // `memo_write` reports a memo that was deleted mid-write by returning a row whose id is
    // NULL, so it does not signal that case by returning no row — a missing row here means the
    // statement failed to report at all, which is not something the caller can act on.
    let memo = memo.ok_or_else(|| AppError::from("memo_write returned no row"))?;
    build_json_response((memo, requester))
}

/// Get all memo groups for the current logged in user.
#[utoipa::path(get, path="/memogroup/",
    responses(
        (status=200, description="List of MemoGroup (id, name) for current logged in user", body=MemoGroupsWithRequester),
        CommonError
    ),
    security(("bearer_auth" = []))
)]
async fn get_memogroups_for_user(
    State(_state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
) -> HandlerResponse {
    trace!("Getting memo groups for user");
    let username = requester.id();

    let memo_group: (Vec<crate::model::MemoGroup>, Requester) =
        db::get_multiple(&db_client, username, &[&username], Select).await?;

    build_json_response(memo_group)
}

/// Get all memo titles for the current logged in user.
#[utoipa::path(get, path="/memo/",
    responses(
        (status=200, description="Memo titles for current logged in user", body=MemoTitleListWithRequester),
    ),
    security(("bearer_auth" = []))
)]
async fn get_memo_titles(
    State(_state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
) -> HandlerResponse {
    let username = requester.id();

    let memo_titles: (Vec<MemoTitle>, Requester) =
        db::get_multiple(&db_client, username, &[], Select).await?;

    build_json_response(memo_titles)
}

#[derive(serde::Deserialize, Debug, Clone, ToSchema)]
struct SearchMemoForm {
    #[schema(example = "test")]
    search: String,
}

/// Full text search for memos for the current logged in user.
#[utoipa::path(post, path="/memo/search",
    request_body(
        content = SearchMemoForm,
        content_type = "application/x-www-form-urlencoded",
        description = "Search string to search for in memos"
    ),
    responses(
        (status=200, description="List of memo titles", body=MemoTitleListWithRequester),
        CommonError
    ),
    security(("bearer_auth" = []))
)]
async fn memo_search(
    State(_state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
    Form(form): Form<SearchMemoForm>,
) -> HandlerResponse {
    let (text, tags) = memo_utils::parse_search(&form.search);
    let memo_titles: (Vec<MemoTitle>, Requester) =
        db::get_multiple(&db_client, requester.id(), &[&text, &tags], Search).await?;

    build_json_response(memo_titles)
}

static FILE_UUID_REGEX: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"^/files/(?<uuid>[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12})\.").unwrap()
});

/// Get the file permissions for a given file UUID for the current logged in user.
/// The original path is passed in the header "X-Original-URI"
#[utoipa::path(
    get,
    path = "/file_auth",
    responses(
        (status = 200, description = "Get memo by ID", body = MemoWithRequester),
        CommonError
    ),
    params(
        ("X-Original-URI" = String, Header, description = "File to authorize", example = "/files/123e4567-e89b-12d3-a456-426614174000.txt"),
    ),
    security(("bearer_auth" = []))
)]
async fn file_auth(
    State(_state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
    headers: HeaderMap,
) -> HandlerResponse {
    // Extract the UUID from the file name (strip extension if present)
    let original_uri = headers
        .get("X-Original-URI")
        .ok_or(AppError::from("Missing X-Original-URI header"))?
        .to_str()
        .map_err(|_| AppError::from("Invalid X-Original-URI header"))?;
    // FIXME: Get rid of unwrap() and handle the error properly
    let uuid = FILE_UUID_REGEX
        .captures(original_uri)
        .unwrap()
        .name("uuid")
        .unwrap()
        .as_str()
        .parse::<uuid::Uuid>()?;
    let level: i32 = 1;
    let (file_auth, requester): (Option<FilePermission>, Requester) = db::get_single(
        &db_client,
        requester.id(),
        &[&uuid, &requester.id(), &level],
    )
    .await?;

    // `file_user_access` is defined in the database rather than in SQL/, so whether it reports
    // "no access" as no row or as a row carrying no rights is not visible from here. Answering
    // the zero-row case as a 500 keeps this endpoint's previous outcome rather than inventing a
    // status for a condition whose meaning has not been established.
    let file_auth =
        file_auth.ok_or_else(|| AppError::from(format!("no file access row for {uuid}")))?;
    trace!("File auth for {uuid} is {:?}", file_auth);
    build_json_response((file_auth, requester))
}

/// Explicit permissions for a memogroup.
#[utoipa::path(get, path="/explicit_permissions/{id}",
    responses(
        (status=200, description="Explicit permissions for a memogroup", body=Vec<ExplicitPermission>),
    ),
    params(
        ("id" = i32, Path, description="MemoGroup id"),
    ),
)]
async fn get_explicit_permissions(
    State(_state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
    Path(memogroup_id): Path<i32>,
) -> HandlerResponse {
    let permissions: (Vec<ExplicitPermission>, Requester) = db::get_multiple(
        &db_client,
        requester.id(),
        &[&memogroup_id, &requester.id()],
        Select,
    )
    .await?;

    build_json_response(permissions)
}

/// Get all user groups for the current logged in user with full details.
#[utoipa::path(get, path="/usergroups",
    responses(
        (status=200, description="Usergroups for current user", body=Object),
        CommonError
    ),
    security(("bearer_auth" = []))
)]
async fn get_usergroups(
    State(_state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
) -> HandlerResponse {
    let json = db::get_json(
        &db_client,
        &requester,
        SQLstr(include_str!("sql/user_groups.sql")),
        &[],
    )
    .await?;
    build_simple_json_response(json)
}

#[derive(serde::Deserialize, Debug, Clone, ToSchema)]
struct AddMemberForm {
    username: String,
}

/// What `add_user_group_member.sql` reports about the insert it attempted.
#[derive(serde::Deserialize, Debug)]
struct AddMemberOutcome {
    /// `added`, `already_member`, `no_user` or `no_group`.
    outcome: String,
}

/// Add a user to one of the caller's own user groups.
///
/// The body names the member by username rather than by id: `/user-roles` is the only endpoint
/// that lists users and it is admin-only, so a username is the one identifier every caller has.
#[utoipa::path(
    post,
    path = "/usergroups/{id}/members",
    params(("id" = i32, Path, description = "user_group.id")),
    request_body = AddMemberForm,
    responses(
        (status = 200, description = "The user group with its members, as it is now", body = Object),
        (status = 403, description = "The group belongs to someone else", body = Object),
        (status = 404, description = "No such group, or not the caller's", body = Object),
        (status = 409, description = "That user is already a member", body = Object),
        (status = 422, description = "No user of that name", body = Object),
        CommonError
    ),
    security(("bearer_auth" = []))
)]
async fn add_user_group_member(
    State(_state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
    Path(group_id): Path<i32>,
    // last extractor consumes the body
    Json(form): Json<AddMemberForm>,
) -> HandlerResponse {
    let member = form.username.trim();
    let username = requester.id();
    debug!("Adding 「{member}」 to user group {group_id} for {username}");

    let (outcome_json, _) = db::get_json(
        &db_client,
        &requester,
        SQLstr(include_str!("sql/add_user_group_member.sql")),
        &[&group_id, &member],
    )
    .await?;

    let outcome: AddMemberOutcome = serde_json::from_str(&outcome_json)?;

    if outcome.outcome != "added" {
        return Ok(match outcome.outcome.as_str() {
            "no_user" => refused(
                StatusCode::UNPROCESSABLE_ENTITY,
                format!("No user named 「{member}」"),
            ),
            "already_member" => refused(
                StatusCode::CONFLICT,
                format!("「{member}」 is already in this group"),
            ),
            // A group that is someone else's and a group that does not exist give the same
            // answer, so the ids of other people's groups cannot be probed.
            _ => refused(StatusCode::NOT_FOUND, "No such user group".to_string()),
        });
    }

    // A second statement, and deliberately not a second CTE: a data-modifying statement and
    // everything around it share one snapshot, so a SELECT in the statement that did the
    // INSERT cannot see the row it added. Reading the group here, after that transaction has
    // committed, is what makes the member list the caller gets back include the new member.
    let (group_json, group_requester) = db::get_json(
        &db_client,
        &requester,
        SQLstr(include_str!("sql/get_user_group.sql")),
        &[&group_id],
    )
    .await?;

    build_simple_json_response((group_json, group_requester))
}

#[derive(serde::Deserialize, Debug, Clone, ToSchema)]
struct NameForm {
    name: String,
}

/// What the group writes report. `outcome` is one of each endpoint's own set; the two payload
/// fields are present only where an endpoint has something extra to say.
#[derive(serde::Deserialize, Debug)]
struct GroupWriteOutcome {
    outcome: String,
    /// A user-group create builds this from the row it inserted.
    #[serde(default)]
    group: Option<serde_json::Value>,
    /// A memo-group create reports the id of what it made, and the handler reads it back.
    #[serde(default)]
    id: Option<i32>,
}

#[derive(serde::Deserialize, Debug, Clone, ToSchema)]
struct CreateMemoGroupForm {
    name: String,
    /// Only an admin is offered this; anyone else gets a group of their own either way.
    #[serde(default)]
    public: bool,
}

#[derive(serde::Deserialize, Debug, Clone, ToSchema)]
struct AccessForm {
    /// 1 for read, 2 for read and write. There is no level meaning "no access".
    access: i32,
}

#[derive(serde::Deserialize, Debug, Clone, ToSchema)]
struct PublicForm {
    public: bool,
}

#[derive(serde::Deserialize, Debug, Clone, ToSchema)]
struct OdateForm {
    /// Epoch milliseconds, the unit `odate` stores and the rest of this schema keeps time in.
    start_time: i64,
    end_time: i64,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    memo_text: Option<String>,
    /// Optional: an entry need not have a location.
    #[serde(default)]
    location_id: Option<i32>,
    /// The column is called `type`, which is why the field is renamed rather than named.
    #[serde(default, rename = "type")]
    odate_type: Option<i32>,
    /// Files to attach, as filestore ids. Absent leaves a saved entry's attachments untouched;
    /// an empty array removes them all. On create, absent or empty attaches none.
    #[serde(default)]
    files: Option<Vec<Uuid>>,
}

#[derive(serde::Deserialize, Debug, Clone, ToSchema)]
struct LocationForm {
    name: String,
    /// Optional: a location with no coordinates is still somewhere to say an entry happened.
    #[serde(default)]
    latitude: Option<f64>,
    #[serde(default)]
    longitude: Option<f64>,
    #[serde(default)]
    timezone: Option<String>,
}

/// What the location and date-type statements report. Each builds its payload from RETURNING, so
/// the row is never read back; `used_by` is the count a delete answers with when the row is still
/// spoken for.
#[derive(serde::Deserialize, Debug)]
struct PlaceOutcome {
    outcome: String,
    #[serde(default)]
    location: Option<serde_json::Value>,
    #[serde(default)]
    odate_type: Option<serde_json::Value>,
    #[serde(default)]
    used_by: Option<i64>,
}

/// What `GET /odates` was asked to look at: the screen's two date fields and its text box.
///
/// The dates are epoch milliseconds, and both are optional: no `from` means from now, and no
/// `until` means no end, which together are the list the screen shows before anyone searches.
/// A text search changes the first of those: with no `from`, it covers the whole calendar rather
/// than what is coming up, because the entry the reader is looking for is usually one that has
/// already happened.
#[derive(serde::Deserialize, Debug)]
struct OdateRange {
    #[serde(default)]
    from: Option<i64>,
    #[serde(default)]
    until: Option<i64>,
    #[serde(default)]
    q: Option<String>,
}

/// What `create_odate.sql` reports about the entry it tried to make.
#[derive(serde::Deserialize, Debug)]
struct OdateOutcome {
    outcome: String,
    #[serde(default)]
    id: Option<i32>,
}

/// Create a user group of the caller's own.
#[utoipa::path(
    post,
    path = "/usergroups",
    request_body = NameForm,
    responses(
        (status = 201, description = "The group that was created", body = Object),
        (status = 409, description = "The caller already has a group by that name", body = Object),
        CommonError
    ),
    security(("bearer_auth" = []))
)]
async fn create_user_group(
    State(_state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
    // last extractor consumes the body
    Json(form): Json<NameForm>,
) -> HandlerResponse {
    let name = form.name.trim();
    let username = requester.id();
    debug!("Creating user group 「{name}」 for {username}");

    if name.is_empty() {
        return Ok(refused(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A user group needs a name".to_string(),
        ));
    }

    let (outcome_json, _) = db::get_json(
        &db_client,
        &requester,
        SQLstr(include_str!("sql/create_user_group.sql")),
        &[&name],
    )
    .await?;

    let outcome: GroupWriteOutcome = serde_json::from_str(&outcome_json)?;

    if outcome.outcome == "no_owner" {
        return Ok(no_owner("user group"));
    }

    if outcome.outcome != "created" {
        return Ok(refused(
            StatusCode::CONFLICT,
            format!("You already have a user group called 「{name}」"),
        ));
    }

    let group = outcome
        .group
        .ok_or_else(|| AppError::bad_request("The user group was created but not reported"))?;

    Ok((StatusCode::CREATED, Json(group)).into_response())
}

/// Rename one of the caller's own user groups.
#[utoipa::path(
    put,
    path = "/usergroups/{id}",
    params(("id" = i32, Path, description = "user_group.id")),
    request_body = NameForm,
    responses(
        (status = 200, description = "The user group with its members, as it is now", body = Object),
        (status = 404, description = "No such group, or not the caller's", body = Object),
        (status = 409, description = "The caller already has a group by that name", body = Object),
        CommonError
    ),
    security(("bearer_auth" = []))
)]
async fn rename_user_group(
    State(_state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
    Path(group_id): Path<i32>,
    // last extractor consumes the body
    Json(form): Json<NameForm>,
) -> HandlerResponse {
    let name = form.name.trim();
    let username = requester.id();
    debug!("Renaming user group {group_id} to 「{name}」 for {username}");

    if name.is_empty() {
        return Ok(refused(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A user group needs a name".to_string(),
        ));
    }

    let (outcome_json, _) = db::get_json(
        &db_client,
        &requester,
        SQLstr(include_str!("sql/rename_user_group.sql")),
        &[&group_id, &name],
    )
    .await?;

    let outcome: GroupWriteOutcome = serde_json::from_str(&outcome_json)?;

    if outcome.outcome != "renamed" {
        return Ok(match outcome.outcome.as_str() {
            "name_taken" => refused(
                StatusCode::CONFLICT,
                format!("You already have a user group called 「{name}」"),
            ),
            _ => refused(StatusCode::NOT_FOUND, "No such user group".to_string()),
        });
    }

    let (group_json, group_requester) = db::get_json(
        &db_client,
        &requester,
        SQLstr(include_str!("sql/get_user_group.sql")),
        &[&group_id],
    )
    .await?;

    build_simple_json_response((group_json, group_requester))
}

/// Delete one of the caller's own user groups, and its members with it.
#[utoipa::path(
    delete,
    path = "/usergroups/{id}",
    params(("id" = i32, Path, description = "user_group.id")),
    responses(
        (status = 204, description = "Deleted, with its members and its access grants"),
        (status = 404, description = "No such group, or not the caller's", body = Object),
        CommonError
    ),
    security(("bearer_auth" = []))
)]
async fn delete_user_group(
    State(_state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
    Path(group_id): Path<i32>,
) -> HandlerResponse {
    debug!("Deleting user group {group_id} for {}", requester.id());

    let (outcome_json, _) = db::get_json(
        &db_client,
        &requester,
        SQLstr(include_str!("sql/delete_user_group.sql")),
        &[&group_id],
    )
    .await?;

    let outcome: GroupWriteOutcome = serde_json::from_str(&outcome_json)?;

    match outcome.outcome.as_str() {
        // 204, with no body: the group is gone, and what it was granted on went with it by
        // the schema's own cascade.
        "removed" => Ok(StatusCode::NO_CONTENT.into_response()),
        _ => Ok(refused(StatusCode::NOT_FOUND, "No such user group".to_string())),
    }
}

/// Create a memo group of the caller's own, public if an admin asks for that.
#[utoipa::path(
    post,
    path = "/memogroups",
    request_body = CreateMemoGroupForm,
    responses(
        (status = 201, description = "The memo group that was created", body = Object),
        (status = 409, description = "The caller already has a memo group by that name", body = Object),
        CommonError
    ),
    security(("bearer_auth" = []))
)]
async fn create_memo_group(
    State(_state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
    // last extractor consumes the body
    Json(form): Json<CreateMemoGroupForm>,
) -> HandlerResponse {
    let name = form.name.trim();
    let username = requester.id();
    debug!(
        "Creating memo group 「{}」 (public: {}) for {}",
        name, form.public, username
    );

    if name.is_empty() {
        return Ok(refused(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A memo group needs a name".to_string(),
        ));
    }

    let (outcome_json, _) = db::get_json(
        &db_client,
        &requester,
        SQLstr(include_str!("sql/create_memo_group.sql")),
        &[&name, &form.public],
    )
    .await?;

    let outcome: GroupWriteOutcome = serde_json::from_str(&outcome_json)?;

    if outcome.outcome == "no_owner" {
        return Ok(no_owner("memo group"));
    }

    if outcome.outcome != "created" {
        return Ok(refused(
            StatusCode::CONFLICT,
            format!("You already have a memo group called 「{name}」"),
        ));
    }

    let group_id = outcome
        .id
        .ok_or_else(|| AppError::bad_request("The memo group was created but not reported"))?;

    let (group_json, _) = db::get_json(
        &db_client,
        &requester,
        SQLstr(include_str!("sql/get_memo_group.sql")),
        &[&group_id],
    )
    .await?;

    Ok((StatusCode::CREATED, build_json_body(group_json)?).into_response())
}

/// Rename one of the caller's own memo groups.
#[utoipa::path(
    put,
    path = "/memogroups/{id}",
    params(("id" = i32, Path, description = "memo_group.id")),
    request_body = NameForm,
    responses(
        (status = 200, description = "The memo group as it is now", body = Object),
        (status = 404, description = "No such group, or not the caller's", body = Object),
        (status = 409, description = "The caller already has a memo group by that name", body = Object),
        CommonError
    ),
    security(("bearer_auth" = []))
)]
async fn rename_memo_group(
    State(_state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
    Path(group_id): Path<i32>,
    // last extractor consumes the body
    Json(form): Json<NameForm>,
) -> HandlerResponse {
    let name = form.name.trim();
    let username = requester.id();
    debug!("Renaming memo group {group_id} to 「{name}」 for {username}");

    if name.is_empty() {
        return Ok(refused(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A memo group needs a name".to_string(),
        ));
    }

    memo_group_write(
        &db_client,
        &requester,
        include_str!("sql/rename_memo_group.sql"),
        &[&group_id, &name],
        group_id,
        "renamed",
        &format!("You already have a memo group called 「{name}」"),
    )
    .await
}

/// Delete one of the caller's own memo groups, and its access grants with it.
#[utoipa::path(
    delete,
    path = "/memogroups/{id}",
    params(("id" = i32, Path, description = "memo_group.id")),
    responses(
        (status = 204, description = "Deleted"),
        (status = 404, description = "No such group, or not the caller's", body = Object),
        CommonError
    ),
    security(("bearer_auth" = []))
)]
async fn delete_memo_group(
    State(_state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
    Path(group_id): Path<i32>,
) -> HandlerResponse {
    debug!("Deleting memo group {group_id} for {}", requester.id());

    let (outcome_json, _) = db::get_json(
        &db_client,
        &requester,
        SQLstr(include_str!("sql/delete_memo_group.sql")),
        &[&group_id],
    )
    .await?;

    let outcome: GroupWriteOutcome = serde_json::from_str(&outcome_json)?;

    if outcome.outcome == "removed" {
        Ok(StatusCode::NO_CONTENT.into_response())
    } else {
        Ok(refused(StatusCode::NOT_FOUND, "No such memo group".to_string()))
    }
}

/// Give a user group access to a memo group, or change the access it has.
#[utoipa::path(
    put,
    path = "/memogroups/{id}/usergroups/{user_group_id}",
    params(
        ("id" = i32, Path, description = "memo_group.id"),
        ("user_group_id" = i32, Path, description = "user_group.id")
    ),
    request_body = AccessForm,
    responses(
        (status = 200, description = "The memo group as it is now", body = Object),
        (status = 400, description = "Access is neither 1 (read) nor 2 (read and write)", body = Object),
        (status = 404, description = "No such memo group or user group, or not the caller's", body = Object),
        CommonError
    ),
    security(("bearer_auth" = []))
)]
async fn set_memo_group_access(
    State(_state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
    Path((group_id, user_group_id)): Path<(i32, i32)>,
    // last extractor consumes the body
    Json(form): Json<AccessForm>,
) -> HandlerResponse {
    let username = requester.id();
    debug!(
        "Setting access {} for user group {user_group_id} on memo group {group_id}, for {username}",
        form.access
    );

    memo_group_write(
        &db_client,
        &requester,
        include_str!("sql/set_memo_group_access.sql"),
        &[&group_id, &user_group_id, &form.access],
        group_id,
        "granted",
        "Access is read (1) or read and write (2)",
    )
    .await
}

/// Take a user group's access to a memo group away.
#[utoipa::path(
    delete,
    path = "/memogroups/{id}/usergroups/{user_group_id}",
    params(
        ("id" = i32, Path, description = "memo_group.id"),
        ("user_group_id" = i32, Path, description = "user_group.id")
    ),
    responses(
        (status = 200, description = "The memo group as it is now", body = Object),
        (status = 404, description = "No such memo group, or not the caller's", body = Object),
        (status = 409, description = "That user group had no access to take away", body = Object),
        CommonError
    ),
    security(("bearer_auth" = []))
)]
async fn revoke_memo_group_access(
    State(_state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
    Path((group_id, user_group_id)): Path<(i32, i32)>,
) -> HandlerResponse {
    let username = requester.id();
    debug!("Revoking user group {user_group_id} on memo group {group_id}, for {username}");

    memo_group_write(
        &db_client,
        &requester,
        include_str!("sql/revoke_memo_group_access.sql"),
        &[&group_id, &user_group_id],
        group_id,
        "revoked",
        "That user group has no access to this memo group",
    )
    .await
}

/// Make a memo group visible to every user, or stop it being. An admin's alone.
#[utoipa::path(
    put,
    path = "/memogroups/{id}/public",
    params(("id" = i32, Path, description = "memo_group.id")),
    request_body = PublicForm,
    responses(
        (status = 200, description = "The memo group as it is now", body = Object),
        (status = 403, description = "Only an admin may publish a memo group", body = Object),
        (status = 404, description = "No such memo group", body = Object),
        CommonError
    ),
    security(("bearer_auth" = []))
)]
async fn set_memo_group_public(
    State(_state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
    Path(group_id): Path<i32>,
    // last extractor consumes the body
    Json(form): Json<PublicForm>,
) -> HandlerResponse {
    let username = requester.id();
    debug!(
        "Setting public={} on memo group {group_id}, for {username}",
        form.public
    );

    let (outcome_json, _) = db::get_json(
        &db_client,
        &requester,
        SQLstr(include_str!("sql/set_memo_group_public.sql")),
        &[&group_id, &form.public],
    )
    .await?;

    let outcome: GroupWriteOutcome = serde_json::from_str(&outcome_json)?;

    match outcome.outcome.as_str() {
        "changed" => {
            let (group_json, _) = db::get_json(
                &db_client,
                &requester,
                SQLstr(include_str!("sql/get_memo_group.sql")),
                &[&group_id],
            )
            .await?;
            Ok(build_json_body(group_json)?.into_response())
        }
        "not_admin" => Ok(refused(
            StatusCode::FORBIDDEN,
            "Only an administrator can make a memo group public".to_string(),
        )),
        _ => Ok(refused(
            StatusCode::NOT_FOUND,
            "No such memo group".to_string(),
        )),
    }
}

/// Runs a memo-group write and, if it succeeded, answers with the group as it now stands.
///
/// Every one of these writes has the same shape: one statement that decides what happened,
/// then a read of the group — in its own statement, because a data-modifying statement and
/// everything around it share one snapshot and could not see the change (add_user_group_member.sql).
/// `success` names the outcome that means it worked; anything else is refused with `conflict`,
/// which each caller words for the outcomes its own statement can produce.
async fn memo_group_write(
    db_client: &deadpool_postgres::Client,
    requester: &User,
    query: &str,
    params: &[&(dyn tokio_postgres::types::ToSql + Sync)],
    group_id: i32,
    success: &str,
    conflict: &str,
) -> HandlerResponse {
    let (outcome_json, _) = db::get_json(db_client, requester, SQLstr(query), params).await?;
    let outcome: GroupWriteOutcome = serde_json::from_str(&outcome_json)?;

    if outcome.outcome != success {
        let (status, message) = match outcome.outcome.as_str() {
            "name_taken" | "not_granted" => (StatusCode::CONFLICT, conflict.to_string()),
            "bad_access" => (StatusCode::BAD_REQUEST, conflict.to_string()),
            "no_user_group" => (
                StatusCode::NOT_FOUND,
                "No such user group, or not yours".to_string(),
            ),
            _ => (StatusCode::NOT_FOUND, "No such memo group".to_string()),
        };
        return Ok(refused(status, message));
    }

    let (group_json, _) = db::get_json(
        db_client,
        requester,
        SQLstr(include_str!("sql/get_memo_group.sql")),
        &[&group_id],
    )
    .await?;

    Ok(build_json_body(group_json)?.into_response())
}

/// The JSON a group read produced, as a body. `db::get_json` hands back the text the database
/// built, so it is parsed to be embedded rather than sent as a JSON string.
fn build_json_body(json: String) -> Result<Json<serde_json::Value>, AppError> {
    Ok(Json(serde_json::from_str(&json)?))
}

/// The caller's own locations, by name.
#[utoipa::path(
    get,
    path = "/locations",
    responses(
        (status = 200, description = "The caller's locations", body = Object),
        CommonError
    ),
    security(("bearer_auth" = []))
)]
async fn list_locations(
    State(_state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
) -> HandlerResponse {
    let username = requester.id();
    trace!("Listing locations for {username}");

    let json = db::get_json(
        &db_client,
        &requester,
        SQLstr(include_str!("sql/list_locations.sql")),
        &[],
    )
    .await?;

    build_simple_json_response(json)
}

/// Create a location of the caller's own.
#[utoipa::path(
    post,
    path = "/locations",
    request_body = LocationForm,
    responses(
        (status = 201, description = "The location that was created", body = Object),
        (status = 409, description = "The caller already has a location by that name", body = Object),
        CommonError
    ),
    security(("bearer_auth" = []))
)]
async fn create_location(
    State(_state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
    // last extractor consumes the body
    Json(form): Json<LocationForm>,
) -> HandlerResponse {
    let name = form.name.trim();
    let username = requester.id();
    debug!("Creating location 「{name}」 for {username}");

    if name.is_empty() {
        return Ok(refused(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A location needs a name".to_string(),
        ));
    }

    let (outcome_json, _) = db::get_json(
        &db_client,
        &requester,
        SQLstr(include_str!("sql/create_location.sql")),
        &[
            &name,
            &form.latitude,
            &form.longitude,
            &form.timezone,
        ],
    )
    .await?;

    let outcome: PlaceOutcome = serde_json::from_str(&outcome_json)?;

    match outcome.outcome.as_str() {
        "created" => {
            let place = outcome
                .location
                .ok_or_else(|| AppError::bad_request("The location was created but not reported"))?;
            Ok((StatusCode::CREATED, Json(place)).into_response())
        }
        "no_owner" => Ok(no_owner("location")),
        _ => Ok(refused(
            StatusCode::CONFLICT,
            format!("You already have a location called 「{name}」"),
        )),
    }
}

/// The caller's own date types, by name.
#[utoipa::path(
    get,
    path = "/odate_types",
    responses(
        (status = 200, description = "The caller's date types", body = Object),
        CommonError
    ),
    security(("bearer_auth" = []))
)]
async fn list_odate_types(
    State(_state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
) -> HandlerResponse {
    let username = requester.id();
    trace!("Listing odate types for {username}");

    let json = db::get_json(
        &db_client,
        &requester,
        SQLstr(include_str!("sql/list_odate_types.sql")),
        &[],
    )
    .await?;

    build_simple_json_response(json)
}

/// Create a date type of the caller's own.
#[utoipa::path(
    post,
    path = "/odate_types",
    request_body = NameForm,
    responses(
        (status = 201, description = "The date type that was created", body = Object),
        (status = 409, description = "The caller already has a date type by that name", body = Object),
        CommonError
    ),
    security(("bearer_auth" = []))
)]
async fn create_odate_type(
    State(_state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
    // last extractor consumes the body
    Json(form): Json<NameForm>,
) -> HandlerResponse {
    let name = form.name.trim();
    let username = requester.id();
    debug!("Creating odate type 「{name}」 for {username}");

    if name.is_empty() {
        return Ok(refused(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A date type needs a name".to_string(),
        ));
    }

    let (outcome_json, _) = db::get_json(
        &db_client,
        &requester,
        SQLstr(include_str!("sql/create_odate_type.sql")),
        &[&name],
    )
    .await?;

    let outcome: PlaceOutcome = serde_json::from_str(&outcome_json)?;

    match outcome.outcome.as_str() {
        "created" => {
            let place = outcome
                .odate_type
                .ok_or_else(|| AppError::bad_request("The date type was created but not reported"))?;
            Ok((StatusCode::CREATED, Json(place)).into_response())
        }
        "no_owner" => Ok(no_owner("date type")),
        _ => Ok(refused(
            StatusCode::CONFLICT,
            format!("You already have a date type called 「{name}」"),
        )),
    }
}

/// Replace one of the caller's own locations.
///
/// The body is the whole location, the same shape `POST /locations` takes: the panel holds every
/// field anyway, and sending only what changed would take the rest away — an absent parameter is
/// a NULL here, so a rename that carried only the name would drop the coordinates.
#[utoipa::path(
    put,
    path = "/locations/{id}",
    request_body = LocationForm,
    params(
        ("id" = i32, Path, description = "location.id")
    ),
    responses(
        (status = 200, description = "The location, as it is now", body = Object),
        (status = 404, description = "No such location, or not the caller's", body = Object),
        (status = 409, description = "The caller already has a location by that name", body = Object),
        CommonError
    ),
    security(("bearer_auth" = []))
)]
async fn update_location(
    State(_state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
    Path(location_id): Path<i32>,
    // last extractor consumes the body
    Json(form): Json<LocationForm>,
) -> HandlerResponse {
    let name = form.name.trim();
    debug!("Updating location {location_id} to 「{name}」");

    if name.is_empty() {
        return Ok(refused(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A location needs a name".to_string(),
        ));
    }

    let (outcome_json, _) = db::get_json(
        &db_client,
        &requester,
        SQLstr(include_str!("sql/update_location.sql")),
        &[
            &location_id,
            &name,
            &form.latitude,
            &form.longitude,
            &form.timezone,
        ],
    )
    .await?;

    let outcome: PlaceOutcome = serde_json::from_str(&outcome_json)?;

    match outcome.outcome.as_str() {
        "updated" => {
            let place = outcome
                .location
                .ok_or_else(|| AppError::bad_request("The location was updated but not reported"))?;
            Ok(Json(place).into_response())
        }
        "no_owner" => Ok(no_owner("location")),
        "name_taken" => Ok(refused(
            StatusCode::CONFLICT,
            format!("You already have a location called 「{name}」"),
        )),
        // A location that is not the caller's and one that does not exist are the same answer,
        // so an id cannot be probed for whose it is.
        _ => Ok(refused(
            StatusCode::NOT_FOUND,
            "No such location".to_string(),
        )),
    }
}

/// Delete one of the caller's own locations.
///
/// Refused while an entry still points at it, finished or not: `odate.location_id` carries no
/// foreign key, so the delete would succeed and leave the entry holding an id for a row that is
/// gone, which the calendar would show as an entry with no location rather than as a change.
#[utoipa::path(
    delete,
    path = "/locations/{id}",
    params(
        ("id" = i32, Path, description = "location.id")
    ),
    responses(
        (status = 204, description = "The location was deleted"),
        (status = 404, description = "No such location, or not the caller's", body = Object),
        (status = 409, description = "An entry still uses this location", body = Object),
        CommonError
    ),
    security(("bearer_auth" = []))
)]
async fn delete_location(
    State(_state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
    Path(location_id): Path<i32>,
) -> HandlerResponse {
    debug!("Deleting location {location_id}");

    let (outcome_json, _) = db::get_json(
        &db_client,
        &requester,
        SQLstr(include_str!("sql/delete_location.sql")),
        &[&location_id],
    )
    .await?;

    let outcome: PlaceOutcome = serde_json::from_str(&outcome_json)?;

    match outcome.outcome.as_str() {
        "removed" => Ok(StatusCode::NO_CONTENT.into_response()),
        "no_owner" => Ok(no_owner("location")),
        "in_use" => Ok(refused(
            StatusCode::CONFLICT,
            still_in_use(outcome.used_by.unwrap_or(0), "location"),
        )),
        _ => Ok(refused(
            StatusCode::NOT_FOUND,
            "No such location".to_string(),
        )),
    }
}

/// Rename one of the caller's own date types.
#[utoipa::path(
    put,
    path = "/odate_types/{id}",
    request_body = NameForm,
    params(
        ("id" = i32, Path, description = "odate_type.id")
    ),
    responses(
        (status = 200, description = "The date type, as it is now", body = Object),
        (status = 404, description = "No such date type, or not the caller's", body = Object),
        (status = 409, description = "The caller already has a date type by that name", body = Object),
        CommonError
    ),
    security(("bearer_auth" = []))
)]
async fn rename_odate_type(
    State(_state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
    Path(type_id): Path<i32>,
    // last extractor consumes the body
    Json(form): Json<NameForm>,
) -> HandlerResponse {
    let name = form.name.trim();
    debug!("Renaming odate type {type_id} to 「{name}」");

    if name.is_empty() {
        return Ok(refused(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A date type needs a name".to_string(),
        ));
    }

    let (outcome_json, _) = db::get_json(
        &db_client,
        &requester,
        SQLstr(include_str!("sql/rename_odate_type.sql")),
        &[&type_id, &name],
    )
    .await?;

    let outcome: PlaceOutcome = serde_json::from_str(&outcome_json)?;

    match outcome.outcome.as_str() {
        "renamed" => {
            let place = outcome.odate_type.ok_or_else(|| {
                AppError::bad_request("The date type was renamed but not reported")
            })?;
            Ok(Json(place).into_response())
        }
        "no_owner" => Ok(no_owner("date type")),
        "name_taken" => Ok(refused(
            StatusCode::CONFLICT,
            format!("You already have a date type called 「{name}」"),
        )),
        _ => Ok(refused(
            StatusCode::NOT_FOUND,
            "No such date type".to_string(),
        )),
    }
}

/// Delete one of the caller's own date types. Refused on the same terms as a location: see
/// `delete_location`.
#[utoipa::path(
    delete,
    path = "/odate_types/{id}",
    params(
        ("id" = i32, Path, description = "odate_type.id")
    ),
    responses(
        (status = 204, description = "The date type was deleted"),
        (status = 404, description = "No such date type, or not the caller's", body = Object),
        (status = 409, description = "An entry still uses this date type", body = Object),
        CommonError
    ),
    security(("bearer_auth" = []))
)]
async fn delete_odate_type(
    State(_state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
    Path(type_id): Path<i32>,
) -> HandlerResponse {
    debug!("Deleting odate type {type_id}");

    let (outcome_json, _) = db::get_json(
        &db_client,
        &requester,
        SQLstr(include_str!("sql/delete_odate_type.sql")),
        &[&type_id],
    )
    .await?;

    let outcome: PlaceOutcome = serde_json::from_str(&outcome_json)?;

    match outcome.outcome.as_str() {
        "removed" => Ok(StatusCode::NO_CONTENT.into_response()),
        "no_owner" => Ok(no_owner("date type")),
        "in_use" => Ok(refused(
            StatusCode::CONFLICT,
            still_in_use(outcome.used_by.unwrap_or(0), "date type"),
        )),
        _ => Ok(refused(
            StatusCode::NOT_FOUND,
            "No such date type".to_string(),
        )),
    }
}

/// Update one of the caller's own calendar entries.
///
/// The body is the whole entry, the same shape `POST /odates` takes: the form holds every field
/// anyway, so sending only the changes would be a second way of saying the same thing.
#[utoipa::path(
    put,
    path = "/odates/{id}",
    params(("id" = i32, Path, description = "odate.id")),
    request_body = OdateForm,
    responses(
        (status = 200, description = "The entry as it is now", body = Object),
        (status = 404, description = "No such entry, or not the caller's", body = Object),
        (status = 422, description = "The interval is backwards, or a location or type is not the caller's", body = Object),
        CommonError
    ),
    security(("bearer_auth" = []))
)]
async fn update_odate(
    State(_state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
    Path(entry_id): Path<i32>,
    // last extractor consumes the body
    Json(form): Json<OdateForm>,
) -> HandlerResponse {
    let username = requester.id();
    debug!(
        "Updating odate {entry_id} for {username}: {}..{}",
        form.start_time, form.end_time
    );

    let (outcome_json, _) = db::get_json(
        &db_client,
        &requester,
        SQLstr(include_str!("sql/update_odate.sql")),
        &[
            &entry_id,
            &form.start_time,
            &form.end_time,
            &form.description,
            &form.memo_text,
            &form.location_id,
            &form.odate_type,
            &form.files,
        ],
    )
    .await?;

    let outcome: OdateOutcome = serde_json::from_str(&outcome_json)?;

    if outcome.outcome != "updated" {
        return Ok(match outcome.outcome.as_str() {
            "no_owner" => no_owner("calendar entry"),
            // An entry that is not the caller's gives the same answer as one that is not there,
            // so ids cannot be probed by trying to change them.
            "no_entry" => refused(StatusCode::NOT_FOUND, "No such entry".to_string()),
            "bad_interval" => refused(
                StatusCode::UNPROCESSABLE_ENTITY,
                "An entry has to end after it starts".to_string(),
            ),
            "bad_location" => refused(
                StatusCode::UNPROCESSABLE_ENTITY,
                "No such location of yours".to_string(),
            ),
            "bad_type" => refused(
                StatusCode::UNPROCESSABLE_ENTITY,
                "No such date type of yours".to_string(),
            ),
            "bad_file" => refused(
                StatusCode::UNPROCESSABLE_ENTITY,
                "A file is not yours or is already attached to another entry".to_string(),
            ),
            _ => refused(StatusCode::BAD_REQUEST, "Could not change the entry".to_string()),
        });
    }

    // A second statement, for the reason the create gives: the UPDATE and a SELECT beside it
    // share one snapshot, so only a read after the transaction commits shows the new values.
    let now = millis_since_epoch();
    let (entry_json, _) = db::get_json(
        &db_client,
        &requester,
        SQLstr(include_str!("sql/get_odate.sql")),
        &[&entry_id, &now],
    )
    .await?;

    Ok(build_json_body(entry_json)?.into_response())
}

/// Delete one of the caller's own calendar entries.
///
/// An entry that is not the caller's answers the same 404 as one that does not exist, so ids
/// cannot be probed by trying to delete them. Nothing else refers to an entry, so unlike a
/// location or a date type there is no in-use case to refuse.
#[utoipa::path(
    delete,
    path = "/odates/{id}",
    params(("id" = i32, Path, description = "odate.id")),
    responses(
        (status = 204, description = "The entry was deleted"),
        (status = 404, description = "No such entry, or not the caller's", body = Object),
        CommonError
    ),
    security(("bearer_auth" = []))
)]
async fn delete_odate(
    State(_state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
    Path(entry_id): Path<i32>,
) -> HandlerResponse {
    debug!("Deleting odate {entry_id}");

    let (outcome_json, _) = db::get_json(
        &db_client,
        &requester,
        SQLstr(include_str!("sql/delete_odate.sql")),
        &[&entry_id],
    )
    .await?;

    let outcome: OdateOutcome = serde_json::from_str(&outcome_json)?;

    match outcome.outcome.as_str() {
        "removed" => Ok(StatusCode::NO_CONTENT.into_response()),
        "no_owner" => Ok(no_owner("calendar entry")),
        _ => Ok(refused(StatusCode::NOT_FOUND, "No such entry".to_string())),
    }
}

/// The caller's calendar entries, soonest first — everything that has not finished, unless a
/// range is asked for.
///
/// "Now" is read here rather than taken from the caller: a clock the server does not control
/// would let a wrong one decide what is happening, and the server already has the time. It is
/// also what `from` defaults to, so the plain `GET /odates` the screen makes on arrival means
/// "coming up" with nothing else said.
#[utoipa::path(
    get,
    path = "/odates",
    params(
        ("from" = Option<i64>, Query, description = "Epoch milliseconds to look from, inclusive. Absent means now, or the beginning of time when q is given."),
        ("until" = Option<i64>, Query, description = "Epoch milliseconds to look up to, exclusive. Absent means no end."),
        ("q" = Option<String>, Query, description = "Full-text search in the entry's description and notes. Absent or empty means no search.")
    ),
    responses(
        (status = 200, description = "The caller's entries in that range, soonest first", body = Object),
        CommonError
    ),
    security(("bearer_auth" = []))
)]
async fn list_odates(
    State(_state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
    Query(range): Query<OdateRange>,
) -> HandlerResponse {
    let now = millis_since_epoch();
    let username = requester.id();
    // An empty text box is no search, not a search for nothing.
    let search = range.q.as_deref().map(str::trim).filter(|q| !q.is_empty());
    // No range given is the reading the screen wants by default: everything not yet finished.
    // A search with no range is the exception — it covers the whole calendar, because what the
    // reader is looking for with a word is usually something that has already happened.
    let from = range.from.unwrap_or(if search.is_some() { 0 } else { now });
    debug!(
        "Listing odates for {username} from {from} until {:?}, search {search:?}",
        range.until
    );

    // A range the caller got backwards is an empty one and answers an empty list, which is what
    // asking for nothing should say. Refusing it would only be a second way to say the same.
    let json = db::get_json(
        &db_client,
        &requester,
        SQLstr(include_str!("sql/list_odates.sql")),
        &[&now, &from, &range.until, &search],
    )
    .await?;

    build_simple_json_response(json)
}

/// Create a calendar entry of the caller's own.
#[utoipa::path(
    post,
    path = "/odates",
    request_body = OdateForm,
    responses(
        (status = 201, description = "The entry that was created", body = Object),
        (status = 422, description = "The interval is backwards, or a location or type is not the caller's", body = Object),
        CommonError
    ),
    security(("bearer_auth" = []))
)]
async fn create_odate(
    State(_state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
    // last extractor consumes the body
    Json(form): Json<OdateForm>,
) -> HandlerResponse {
    let username = requester.id();
    debug!(
        "Creating odate for {username}: {}..{}",
        form.start_time, form.end_time
    );

    let (outcome_json, _) = db::get_json(
        &db_client,
        &requester,
        SQLstr(include_str!("sql/create_odate.sql")),
        &[
            &form.start_time,
            &form.end_time,
            &form.description,
            &form.memo_text,
            &form.location_id,
            &form.odate_type,
            &form.files,
        ],
    )
    .await?;

    let outcome: OdateOutcome = serde_json::from_str(&outcome_json)?;

    if outcome.outcome != "created" {
        // A location or type that is not the caller's and one that does not exist are the same
        // answer, so guessing an id tells the caller nothing about whose it is.
        return Ok(match outcome.outcome.as_str() {
            "no_owner" => no_owner("calendar entry"),
            "bad_interval" => refused(
                StatusCode::UNPROCESSABLE_ENTITY,
                "An entry has to end after it starts".to_string(),
            ),
            "bad_location" => refused(
                StatusCode::UNPROCESSABLE_ENTITY,
                "No such location of yours".to_string(),
            ),
            "bad_type" => refused(
                StatusCode::UNPROCESSABLE_ENTITY,
                "No such date type of yours".to_string(),
            ),
            "bad_file" => refused(
                StatusCode::UNPROCESSABLE_ENTITY,
                "A file is not yours or is already attached to another entry".to_string(),
            ),
            _ => refused(
                StatusCode::BAD_REQUEST,
                "Could not create the entry".to_string(),
            ),
        });
    }

    let id = outcome
        .id
        .ok_or_else(|| AppError::bad_request("The entry was created but not reported"))?;

    // A second statement, for the reason the group writes give: the INSERT and a SELECT beside
    // it share one snapshot, so only a read after the transaction commits shows the new row.
    // "Now" goes along so the entry is described the same way the list would describe it.
    let now = millis_since_epoch();
    let (entry_json, _) = db::get_json(
        &db_client,
        &requester,
        SQLstr(include_str!("sql/get_odate.sql")),
        &[&id, &now],
    )
    .await?;

    Ok((StatusCode::CREATED, build_json_body(entry_json)?).into_response())
}

/// Remove a user from one of the caller's own user groups.
///
/// The member is named by username, like the endpoint that adds one, and for the same reason.
#[utoipa::path(
    delete,
    path = "/usergroups/{id}/members/{username}",
    params(
        ("id" = i32, Path, description = "user_group.id"),
        ("username" = String, Path, description = "users.username of the member to remove")
    ),
    responses(
        (status = 200, description = "The user group with its members, as it is now", body = Object),
        (status = 404, description = "No such group, or not the caller's", body = Object),
        (status = 409, description = "That user is not a member", body = Object),
        CommonError
    ),
    security(("bearer_auth" = []))
)]
async fn remove_user_group_member(
    State(_state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
    Path((group_id, member)): Path<(i32, String)>,
) -> HandlerResponse {
    let member = member.trim();
    let username = requester.id();
    debug!("Removing 「{member}」 from user group {group_id} for {username}");

    let (outcome_json, _) = db::get_json(
        &db_client,
        &requester,
        SQLstr(include_str!("sql/remove_user_group_member.sql")),
        &[&group_id, &member],
    )
    .await?;

    let outcome: AddMemberOutcome = serde_json::from_str(&outcome_json)?;

    if outcome.outcome != "removed" {
        return Ok(match outcome.outcome.as_str() {
            // Not a member covers a name that is real and a name that is not: telling those
            // two apart would be a way to ask which usernames exist.
            "not_member" => refused(
                StatusCode::CONFLICT,
                format!("「{member}」 is not in this group"),
            ),
            _ => refused(StatusCode::NOT_FOUND, "No such user group".to_string()),
        });
    }

    // A second statement, for the reason add_user_group_member gives: the DELETE and a SELECT
    // beside it share one snapshot, so only a read after the transaction commits shows the
    // member actually gone.
    let (group_json, group_requester) = db::get_json(
        &db_client,
        &requester,
        SQLstr(include_str!("sql/get_user_group.sql")),
        &[&group_id],
    )
    .await?;

    build_simple_json_response((group_json, group_requester))
}

/// Refused because the caller's name did not resolve to a user, so there is nobody to own what
/// was asked for. The name comes from the token rather than from the caller, so this is a fault
/// on our side; saying so beats writing a row owned by nobody, which nobody could then see or
/// delete.
fn no_owner(what: &str) -> Response {
    refused(
        StatusCode::FORBIDDEN,
        format!("Could not tell who you are, so the {what} was not created"),
    )
}

/// A refusal the caller is meant to read, in the same `{"error": "..."}` shape `AppError`
/// answers in, so the app has one thing to parse whatever refused it.
fn refused(status: StatusCode, message: String) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

/// Why a location or a date type would not be deleted, said the way a visitor would read it.
/// One entry is not "1 entries", and the count is the only thing that tells them what to change.
fn still_in_use(count: i64, what: &str) -> String {
    match count {
        1 => format!("1 entry still uses this {what}"),
        n => format!("{n} entries still use this {what}"),
    }
}

/// Get all memo groups for the current logged in user with full details.
#[utoipa::path(get, path="/memogroups",
    responses(
        (status=200, description="Memogroups for current user", body=Object),
        CommonError
    ),
    security(("bearer_auth" = []))
)]
async fn get_memogroups(
    State(_state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
) -> HandlerResponse {
    let json = db::get_json(
        &db_client,
        &requester,
        SQLstr(include_str!("sql/memo_groups.sql")),
        &[],
    )
    .await?;
    build_simple_json_response(json)
}

/// Show the status of the file store, including files that are in the database but not on disk, and
/// files that are on disk but not in the database. This is an admin-only endpoint.
#[utoipa::path(get, path="/admin/files",
    responses(
        (status=200, description="File store status", body=FilestoreResultWithRequester),
        CommonError
    ),
    security(("bearer_auth" = []))
)]
async fn file_list(
    State(state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
    _admin: RequireAdmin,
) -> HandlerResponse {
    let (files, requester) = db::get_multiple(&db_client, requester.id(), &[], Select).await?;
    let files_in_dir = ls(&state.settings.file_storage.path)?;
    let set: HashSet<&str> = files_in_dir
        .iter()
        .map(|f| f.filename_no_extension())
        .collect();
    let db_only: Vec<&FilestoreFileDB> = files
        .iter()
        .filter(|f: &&FilestoreFileDB| !set.contains(f.id.to_string().as_str()))
        .collect();
    let db_set = files.iter().map(|f| f.id).collect::<HashSet<uuid::Uuid>>();
    let dir_only: Vec<FilestoreFile> = files_in_dir
        .into_iter()
        .filter(|f| {
            if let Ok(uuid) = &f.filename_no_extension().parse::<uuid::Uuid>() {
                !db_set.contains(uuid)
            } else {
                true
            }
        })
        .collect();

    build_json_response((FilestoreResult { db_only, dir_only }, requester))
}

fn ls(path: &str) -> Result<Vec<FilestoreFile>, GenericError> {
    let mut result = Vec::<FilestoreFile>::new();
    let dir = std::fs::read_dir(path)?;
    for entry in dir {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            result.push(FilestoreFile {
                filename: entry.file_name().to_string_lossy().to_string(),
            });
        }
    }
    Ok(result)
}

/// Get memo statistics for the whole system. This is an admin-only endpoint.
#[utoipa::path(get, path="/admin/memo_stats",
    responses(
        (status=200, description="File store status", body=Object),
        CommonError
    ),
    security(("bearer_auth" = []))
)]
async fn get_memo_stats(
    State(_state): State<Arc<AppState>>,
    DbConn(db_client): DbConn,
    Extension(requester): Extension<User>,
    _admin: RequireAdmin,
) -> HandlerResponse {
    let json = db::get_json(
        &db_client,
        &requester,
        SQLstr(include_str!("sql/admin/memo_stats.sql")),
        &[],
    )
    .await?;
    build_simple_json_response(json)
}

/// Get all user groups for the whole system. This is an admin-only endpoint.
#[utoipa::path(get, path="/admin/all_user_groups",
    responses(
        (status=200, description="File store status", body=Object),
        CommonError
    ),
    security(("bearer_auth" = []))
)]
async fn get_all_usergroups(
    State(_state): State<Arc<AppState>>,
    DbConn(db_client): DbConn,
    Extension(requester): Extension<User>,
    _admin: RequireAdmin,
) -> HandlerResponse {
    let json = db::get_json(
        &db_client,
        &requester,
        SQLstr(include_str!("sql/admin/all_user_groups.sql")),
        &[],
    )
    .await?;
    build_simple_json_response(json)
}

use axum::extract::Multipart;
use std::path::Path as StdPath;
use tokio::fs::File;
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

#[utoipa::path(
    put,
    path = "/upload",
    tag = "files",
    request_body(
        content_type = "multipart/form-data"
    ),
    responses(
        (status = 201, description = "File uploaded successfully", body = UploadResponseWithRequester),
        (status = 400, description = "Missing file or invalid form field payload", body = String),
        (status = 500, description = "Failed to create directory or store file", body = String)
    )
)]
pub async fn upload_handler(
    State(state): State<Arc<AppState>>,
    Extension(requester): Extension<User>,
    DbConn(db_client): DbConn,
    mut multipart: Multipart,
) -> HandlerResponse {
    let mut memo_group_id: Option<i32> = None;
    let mut memo_id: Option<i32> = None;
    let mut file_data: Option<(String, Uuid, String, String)> = None; // (original_name, saved_as, path)

    let upload_dir = &state.settings.file_storage.path;
    debug!("Ensure the upload directory exists");
    if let Err(err) = tokio::fs::create_dir_all(upload_dir).await {
        return Ok((
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Upload directory does not exist and failed to create it: {err}"),
        )
            .into_response());
    }

    while let Some(mut field) = multipart.next_field().await? {
        let name = field.name().unwrap_or("").to_string();

        if name == "memo_group_id" {
            let text = field
                .text()
                .await
                .map_err(|err| AppError::from(format!("Invalid text field: {err}")))?;

            if !text.trim().is_empty() {
                memo_group_id = text.trim().parse::<i32>().ok();
            }
        } else if name == "memo_id" {
            let text = field
                .text()
                .await
                .map_err(|err| AppError::from(format!("Invalid text field: {err}")))?;

            if !text.trim().is_empty() {
                memo_id = text.trim().parse::<i32>().ok();
            }
        } else if field.file_name().is_some() {
            let original_name = field.file_name().unwrap().to_string();
            debug!("Original file name: 「{original_name}」");

            let extension = StdPath::new(&original_name)
                .extension()
                .and_then(|ext| ext.to_str())
                .unwrap_or("");
            debug!("Extension: 「{extension}」");

            let uuid = Uuid::now_v7();
            let new_filename = if extension.is_empty() {
                uuid.to_string()
            } else {
                format!("{uuid}.{extension}")
            };

            let file_path = StdPath::new(upload_dir).join(&new_filename);

            let mut file = File::create(&file_path)
                .await
                .map_err(|err| AppError::from(format!("Failed to create file: {err}")))?;

            debug!("Start reading the file data");
            while let Some(chunk) = field.chunk().await? {
                // pass explicit slice reference to write_all to help the compiler infer the correct
                // type
                file.write_all(&chunk[..])
                    .await
                    .map_err(|err| AppError::from(format!("Failed to write to file: {err}")))?;
            }

            file_data = Some((
                original_name,
                uuid,
                new_filename,
                file_path.to_string_lossy().into_owned(),
            ));
        }
    }

    // Ensure a file was actually processed
    let (original_filename, uuid, saved_as, _path) =
        file_data.ok_or_else(|| AppError::bad_request("No file found in request body"))?;

    let (rows_inserted, requester) = db::execute(
        &db_client,
        requester.id(),
        include_str!("sql/insert_filestore.sql"),
        &[
            &uuid,
            &original_filename,
            &memo_group_id,
            &millis_since_epoch(),
            &memo_id,
        ],
    )
    .await?;
    debug!(
        "Number of rows inserted into filestore table: {}",
        rows_inserted
    );
    build_json_response((
        UploadResponse {
            id: uuid,
            filename: saved_as,
            original_filename,
        },
        requester,
    ))
}
