use serde::Serialize;
use tokio_postgres::row::Row;
use utoipa::ToSchema;
use uuid::Uuid;

/// This trait is used to define the SQL query that is used to fetch the data from the database.
pub trait DBPersistence {
    fn query() -> &'static str;
    fn search() -> &'static str {
        Self::query()
    }
}

/// This trait is used to define the name in the JSON response of the type.
/// "my_name": { ... }
pub trait Named {
    fn name() -> &'static str {
        std::any::type_name::<Self>()
    }
}

#[derive(Serialize, ToSchema, Clone, Debug)]
pub struct Requester<'a> {
    pub id: i32,
    pub username: &'a str,
}

impl<'a> Requester<'a> {
    pub fn new(id: i32, username: &'a str) -> Self {
        Self { id, username }
    }
}

#[derive(Serialize, ToSchema)]
pub struct MemoTitle {
    pub id: i32,
    pub title: Option<String>,
    pub user_id: i32,
    pub savetime: Option<i64>,
}

impl DBPersistence for MemoTitle {
    fn query() -> &'static str {
        include_str!("sql/get_all_memo_titles.sql")
    }

    fn search() -> &'static str {
        include_str!("sql/search_memo.sql")
    }
}

impl From<Row> for MemoTitle {
    fn from(row: Row) -> Self {
        Self {
            id: row.get("id"),
            title: row.get("title"),
            user_id: row.get("user_id"),
            savetime: row.get("savetime"),
        }
    }
}

impl Named for Vec<MemoTitle> {
    fn name() -> &'static str {
        "memos"
    }
}

#[derive(Serialize, ToSchema)]
pub struct MemoGroup {
    pub id: i32,
    pub name: String,
}

impl DBPersistence for MemoGroup {
    fn query() -> &'static str {
        include_str!("sql/get_memo_groups_for_user.sql")
    }
}

impl From<Row> for MemoGroup {
    fn from(row: Row) -> Self {
        Self {
            id: row.get("o_id"),
            name: row.get("o_name"),
        }
    }
}

impl Named for MemoGroup {
    fn name() -> &'static str {
        "memogroups"
    }
}

#[derive(Serialize, ToSchema)]
pub struct Memo {
    pub id: i32,
    pub title: Option<String>,
    pub memotext: Option<String>,
    pub savetime: Option<i64>,
    pub memogroup: Option<MemoGroup>,
    pub user: MemoUser,
    pub access_level: Option<i32>,
}

impl Named for Memo {
    fn name() -> &'static str {
        "memo"
    }
}

#[derive(Serialize, ToSchema)]
pub struct MemoUser {
    pub id: i32,
    pub name: Option<String>,
}

impl From<Row> for Memo {
    fn from(row: Row) -> Self {
        // display all field names to make sure they are correct
        //log::trace!("{:?}", row.columns());
        let group_id: Option<i32> = row.get("group_id");
        let memo_group = group_id.map(|id| MemoGroup {
            id,
            name: row.get("group_name"),
        });

        Self {
            id: row.get("id"),
            title: row.get("title"),
            memotext: row.get("memotext"),
            savetime: row.get("savetime"),
            memogroup: memo_group,
            user: MemoUser {
                id: row.get("user_id"),
                name: row.get("username"),
            },
            access_level: row.get("access_level"),
        }
    }
}

impl DBPersistence for Memo {
    fn query() -> &'static str {
        include_str!("sql/get_memo.sql")
    }
}

/// One archived version of a memo: the state it held *before* the change that followed it.
///
/// `memo_write` writes one of these per update, so a memo's history is all of its previous states
/// and none of its current one — the current one is the memo itself.
#[derive(Serialize, ToSchema)]
pub struct MemoHistory {
    pub id: i32,
    pub memo_id: i32,
    pub title: Option<String>,
    pub memotext: Option<String>,
    /// When this version was saved, in the same epoch milliseconds as the memo's own.
    pub savetime: Option<i64>,
    /// The memo's group at that version. Null when it had none, or when the group has since gone.
    pub memogroup: Option<MemoGroup>,
    /// The memo's owner at that version.
    pub user: MemoUser,
    /// Who saved it. Nullable because the column is, and a row from before a saver was recorded
    /// has none.
    pub saveuser: Option<MemoUser>,
}

impl From<Row> for MemoHistory {
    fn from(row: Row) -> Self {
        let saver_id: Option<i32> = row.get("saveuser_id");
        let saveuser = saver_id.map(|id| MemoUser {
            id,
            name: row.get("saveusername"),
        });
        let group_id: Option<i32> = row.get("group_id");
        let memogroup = group_id.map(|id| MemoGroup {
            id,
            // The query coalesces this to an empty string when the group row is gone.
            name: row.get("group_name"),
        });

        Self {
            id: row.get("id"),
            memo_id: row.get("memo_id"),
            title: row.get("title"),
            memotext: row.get("memotext"),
            savetime: row.get("savetime"),
            memogroup,
            user: MemoUser {
                id: row.get("user_id"),
                name: row.get("username"),
            },
            saveuser,
        }
    }
}

impl DBPersistence for MemoHistory {
    fn query() -> &'static str {
        include_str!("sql/memo_history.sql")
    }
}

/// What `GET /memo/{id}/history` answers: the memo as `GET /memo/{id}` gives it, every version
/// before it, and who asked. Named here for the OpenAPI schema; the handler builds the same shape
/// with `json!`, the way `build_json_response` does.
#[derive(Serialize, ToSchema)]
pub struct MemoWithHistory<'a> {
    pub memo: Memo,
    pub history: Vec<MemoHistory>,
    pub requester: Requester<'a>,
}

#[derive(Serialize, ToSchema)]
pub struct GetWriteMemo {
    #[serde(flatten)]
    memo: Option<Memo>,
}

impl From<Row> for GetWriteMemo {
    fn from(row: Row) -> Self {
        // not all memos are assigned to groups
        let group_id: Option<i32> = row.get("io_memo_group_id");
        let memo_group = group_id.map(|id| MemoGroup {
            id,
            name: row.get("o_memo_group_name"),
        });

        // when a memo gets deleted we don't get the id back
        let memo_id: Option<i32> = row.get("io_memo_id");
        let memo = memo_id.map(|id| Memo {
            id,
            title: row.get("io_memo_title"),
            memotext: row.get("io_memo_memotext"),
            savetime: row.get("io_savetime"),
            memogroup: memo_group,
            user: MemoUser {
                id: row.get("o_user_id"),
                name: row.get("o_username"),
            },
            // memo_write reports this now, computed by the same function the read path uses
            // (see SQL/Updates/003). A column the function does not return panics rather than
            // erroring, so the migration has to be applied before this binary is deployed.
            access_level: row.get("o_access_level"),
        });

        Self { memo }
    }
}

impl DBPersistence for GetWriteMemo {
    fn query() -> &'static str {
        include_str!("sql/write_memo.sql")
    }
}

impl Named for GetWriteMemo {
    fn name() -> &'static str {
        "memo"
    }
}

#[derive(Serialize, ToSchema)]
pub struct ExplicitPermission {
    pub memo_group_id: i32,
    pub memo_group_name: Option<String>,
    pub user_group_id: i32,
    pub user_group_name: Option<String>,
    pub user_id: i32,
    pub username: Option<String>,
    pub access: i32,
}

impl From<Row> for ExplicitPermission {
    fn from(row: Row) -> Self {
        Self {
            memo_group_id: row.get("memo_group_id"),
            memo_group_name: row.get("memo_group_name"),
            user_group_id: row.get("user_group_id"),
            user_group_name: row.get("user_group_name"),
            user_id: row.get("user_id"),
            username: row.get("username"),
            access: row.get("access"),
        }
    }
}

impl DBPersistence for ExplicitPermission {
    fn query() -> &'static str {
        include_str!("sql/get_explicit_memo_permissions.sql")
    }
}

impl Named for Vec<MemoGroup> {
    fn name() -> &'static str {
        "memogroups"
    }
}

impl Named for Vec<ExplicitPermission> {
    fn name() -> &'static str {
        "permissions"
    }
}

#[derive(Serialize, Debug, ToSchema)]
pub struct FilePermission {
    user_id: i32,
    username: String,
    memo_group_id: Option<i32>,
    access: i32,
}

impl From<Row> for FilePermission {
    fn from(row: Row) -> Self {
        Self {
            user_id: row.get("o_user_id"),
            username: row.get("o_username"),
            memo_group_id: row.get("o_memo_group_id"),
            access: row.get("o_access"),
        }
    }
}

impl DBPersistence for FilePermission {
    fn query() -> &'static str {
        include_str!("sql/get_file_security.sql")
    }
}

impl Named for FilePermission {
    fn name() -> &'static str {
        "FilePermission"
    }
}

#[derive(Serialize, ToSchema)]
pub struct FilestoreFileDB {
    pub id: Uuid,
    pub user_id: i32,
    pub filename: String,
    pub memo_group_id: Option<i32>,
    pub uploaded_on: i64,
    /// The memo the file was uploaded into, or null once that memo has been deleted (or the
    /// file is not linked to one).
    pub memo_id: Option<i32>,
}

#[derive(Serialize, ToSchema)]
pub struct FilestoreFile {
    pub filename: String,
}

impl FilestoreFile {
    pub fn filename_no_extension(&self) -> &str {
        if let Some(pos) = self.filename.find('.') {
            &self.filename[..pos]
        } else {
            &self.filename
        }
    }
}

impl Named for Vec<FilestoreFileDB> {
    fn name() -> &'static str {
        "db_file_entries"
    }
}

impl From<Row> for FilestoreFileDB {
    fn from(row: Row) -> Self {
        Self {
            id: row.get("id"),
            user_id: row.get("user_id"),
            filename: row.get("filename"),
            memo_group_id: row.get("memo_group_id"),
            uploaded_on: row.get("uploaded_on"),
            memo_id: row.get("memo_id"),
        }
    }
}

impl DBPersistence for FilestoreFileDB {
    fn query() -> &'static str {
        include_str!("sql/admin/filestore.sql")
    }
}

/// One file linked to a memo, for the delete confirmation.
#[derive(Serialize, ToSchema)]
pub struct MemoFile {
    pub id: Uuid,
    pub filename: Option<String>,
}

impl From<Row> for MemoFile {
    fn from(row: Row) -> Self {
        Self {
            id: row.get("id"),
            filename: row.get("filename"),
        }
    }
}

impl DBPersistence for MemoFile {
    fn query() -> &'static str {
        include_str!("sql/memo_files.sql")
    }
}

#[derive(serde::Serialize, ToSchema)]
pub struct FilestoreResult<'a> {
    pub db_only: Vec<&'a FilestoreFileDB>,
    pub dir_only: Vec<FilestoreFile>,
}

impl Named for FilestoreResult<'_> {
    fn name() -> &'static str {
        "filestore"
    }
}


/// This macro generates types for utoipa
macro_rules! response_with_requester {
    ($struct_name:ident, $field_name:ident, $data_type:ty) => {
        #[derive(serde::Serialize, utoipa::ToSchema)]
        pub struct $struct_name<'a> {
            pub $field_name: $data_type,
            pub requester: Requester<'a>,
        }
    };
}

#[derive(serde::Serialize, Debug, ToSchema)]
pub struct UploadResponse {
    /// The filestore id, which is also the UUID part of the saved filename.
    pub id: Uuid,
    pub filename: String,
    pub original_filename: String,
}

impl Named for UploadResponse {
    fn name() -> &'static str {
        "file"
    }
}

// TODO adapt the macro to use the Named trait to automatically generate the field name.
// Automatically generates structs with #[derive(Serialize, ToSchema)]
response_with_requester!(MemoWithRequester, memo, Memo);
response_with_requester!(GetWriteMemoWithRequester, memo, GetWriteMemo);
response_with_requester!(MemoGroupsWithRequester, memogroups, Vec<MemoGroup>);
response_with_requester!(MemoTitleListWithRequester, memos, Vec<MemoTitle>);
response_with_requester!(FilestoreResultWithRequester, filestore, FilestoreResult<'a>);
response_with_requester!(UploadResponseWithRequester, file, FilestoreResult<'a>);

