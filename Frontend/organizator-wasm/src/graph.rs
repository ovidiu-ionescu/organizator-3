use std::collections::{HashMap, HashSet};

use graphviz_pure::render_dot;
use pulldown_cmark::{Event, Options, Parser, Tag};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub struct GraphMemo {
    pub id: i32,
    pub title: String,
    pub text: String,
}

#[allow(dead_code)]
pub fn memo_graph_svg_from_json(input: &str, origin: Option<&str>) -> String {
    memo_graph_svg_from_json_for_memo(input, origin, None)
}

pub fn memo_graph_svg_from_json_for_memo(
    input: &str,
    origin: Option<&str>,
    current_id: Option<i32>,
) -> String {
    memo_graph_svg_for_memo(&parse_memos_json(input), origin, current_id)
}

#[allow(dead_code)]
pub fn memo_graph_svg(memos: &[GraphMemo], origin: Option<&str>) -> String {
    memo_graph_svg_for_memo(memos, origin, None)
}

/// The graph of all the memo links among the given memos, without a current memo.
///
/// Isolated memos and one-node components are left out: a graph of one box has nothing to say
/// about links, so the search screen only shows graphs with two or more nodes. Returns an empty
/// string when nothing with links is left.
pub fn memo_links_graph_svg_from_json(input: &str, origin: Option<&str>) -> String {
    memo_links_graph_svg(&parse_memos_json(input), origin)
}

pub fn memo_links_graph_svg(memos: &[GraphMemo], origin: Option<&str>) -> String {
    let memos = normalize_memos(memos);
    if memos.is_empty() {
        return String::new();
    }

    let links = collect_links(&memos, origin);
    let (memos, links) = keep_components_with_at_least(memos, links, 2);
    if memos.len() < 2 {
        return String::new();
    }
    render_dot_svg(&graph_to_dot(&memos, &links, None))
}

pub fn memo_graph_svg_for_memo(
    memos: &[GraphMemo],
    origin: Option<&str>,
    current_id: Option<i32>,
) -> String {
    let memos = normalize_memos(memos);
    if memos.is_empty() {
        return empty_svg();
    }

    let links = collect_links(&memos, origin);
    let (memos, links) = restrict_to_component(memos, links, current_id);
    if memos.is_empty() {
        return empty_svg();
    }
    render_dot_svg(&graph_to_dot(&memos, &links, current_id))
}

fn collect_links(memos: &[GraphMemo], origin: Option<&str>) -> Vec<(i32, i32)> {
    let known: HashSet<i32> = memos.iter().map(|memo| memo.id).collect();
    let mut seen: HashSet<(i32, i32)> = HashSet::new();
    let mut links = Vec::new();
    for memo in memos {
        for target_id in extract_internal_links(&memo.text, origin) {
            if known.contains(&target_id) && seen.insert((memo.id, target_id)) {
                links.push((memo.id, target_id));
            }
        }
    }
    links
}

/// Keep the connected component that holds the current memo.
///
/// The graph is about the place of one memo in the link structure, not about every other memo
/// the user happens to have cached. Links are followed in both directions here: a memo that
/// links to the current one belongs to its graph just as one the current memo links to does.
fn restrict_to_component(
    memos: Vec<GraphMemo>,
    links: Vec<(i32, i32)>,
    current_id: Option<i32>,
) -> (Vec<GraphMemo>, Vec<(i32, i32)>) {
    let Some(current_id) = current_id else {
        return (memos, links);
    };
    if !memos.iter().any(|memo| memo.id == current_id) {
        return (Vec::new(), Vec::new());
    }

    let mut neighbors: HashMap<i32, Vec<i32>> = HashMap::new();
    for &(from, to) in &links {
        if from != to {
            neighbors.entry(from).or_default().push(to);
            neighbors.entry(to).or_default().push(from);
        }
    }

    let mut kept_ids: HashSet<i32> = HashSet::new();
    let mut stack = vec![current_id];
    kept_ids.insert(current_id);
    while let Some(id) = stack.pop() {
        if let Some(adjacent) = neighbors.get(&id) {
            for &neighbor in adjacent {
                if kept_ids.insert(neighbor) {
                    stack.push(neighbor);
                }
            }
        }
    }

    let kept_memos: Vec<GraphMemo> = memos
        .into_iter()
        .filter(|memo| kept_ids.contains(&memo.id))
        .collect();
    let kept_links: Vec<(i32, i32)> = links
        .into_iter()
        .filter(|(from, to)| kept_ids.contains(from) && kept_ids.contains(to))
        .collect();
    (kept_memos, kept_links)
}

/// Keep only the connected components with at least `min_nodes` memos.
///
/// The graph is drawn from directed links, but a component is found through them in either
/// direction: a memo linking to the current one is in the same component as one it links to.
/// Self-links do not connect a memo to another node and so cannot turn its one-node component
/// into a two-node one.
fn keep_components_with_at_least(
    memos: Vec<GraphMemo>,
    links: Vec<(i32, i32)>,
    min_nodes: usize,
) -> (Vec<GraphMemo>, Vec<(i32, i32)>) {
    let mut neighbors: HashMap<i32, Vec<i32>> = HashMap::new();
    for &(from, to) in &links {
        if from != to {
            neighbors.entry(from).or_default().push(to);
            neighbors.entry(to).or_default().push(from);
        }
    }

    let mut visited: HashSet<i32> = HashSet::new();
    let mut kept_ids: HashSet<i32> = HashSet::new();
    for memo in &memos {
        if !visited.insert(memo.id) {
            continue;
        }
        let mut component = Vec::new();
        let mut stack = vec![memo.id];
        while let Some(id) = stack.pop() {
            component.push(id);
            if let Some(adjacent) = neighbors.get(&id) {
                for &neighbor in adjacent {
                    if visited.insert(neighbor) {
                        stack.push(neighbor);
                    }
                }
            }
        }
        if component.len() >= min_nodes {
            kept_ids.extend(component);
        }
    }

    let kept_memos: Vec<GraphMemo> = memos
        .into_iter()
        .filter(|memo| kept_ids.contains(&memo.id))
        .collect();
    let kept_links: Vec<(i32, i32)> = links
        .into_iter()
        .filter(|(from, to)| kept_ids.contains(from) && kept_ids.contains(to))
        .collect();
    (kept_memos, kept_links)
}

fn graph_to_dot(memos: &[GraphMemo], links: &[(i32, i32)], current_id: Option<i32>) -> String {
    let mut dot = String::from(
        "digraph memo_graph {\n  rankdir=\"LR\";\n  bgcolor=\"transparent\";\n  pad=\"0.2\";\n  nodesep=\"0.35\";\n  ranksep=\"0.5\";\n  node [shape=\"box\", style=\"rounded,filled\", fillcolor=\"white\", color=\"black\", fontcolor=\"black\", fontname=\"Arial\", fontsize=\"12\", margin=\"0.18,0.07\"];\n  edge [color=\"black\", arrowsize=\"0.8\"];\n",
    );
    let mut names: HashMap<i32, String> = HashMap::new();
    for (index, memo) in memos.iter().enumerate() {
        let name = format!("m{index}");
        let current = if Some(memo.id) == current_id {
            ", class=\"current\", penwidth=\"2.5\""
        } else {
            ""
        };
        dot.push_str(&format!(
            "  {name} [label=\"{}\", id=\"memo-{}\"{current}];\n",
            escape_dot(&memo.title),
            memo.id
        ));
        names.insert(memo.id, name);
    }
    for &(from, to) in links {
        if let (Some(source), Some(target)) = (names.get(&from), names.get(&to)) {
            dot.push_str(&format!("  {source} -> {target};\n"));
        }
    }
    dot.push_str("}\n");
    dot
}

fn render_dot_svg(dot: &str) -> String {
    match render_dot(dot, "dot", "svg") {
        Ok(rendered) => {
            let output = rendered.into_output();
            output
                .find("<svg")
                .map(|start| output[start..].to_string())
                .unwrap_or(output)
        }
        Err(_) => empty_svg(),
    }
}

fn parse_memos_json(input: &str) -> Vec<GraphMemo> {
    let Ok(value) = serde_json::from_str::<Value>(input) else {
        return Vec::new();
    };
    let Some(items) = value.as_array() else {
        return Vec::new();
    };

    let mut memos = Vec::new();
    for item in items {
        let Some(id) = item
            .get("id")
            .and_then(Value::as_i64)
            .and_then(|id| i32::try_from(id).ok())
        else {
            continue;
        };
        let text = item
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let title = item
            .get("title")
            .and_then(Value::as_str)
            .map(normalize_title)
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| normalize_title(&text));
        memos.push(GraphMemo { id, title, text });
    }
    memos
}

fn normalize_memos(memos: &[GraphMemo]) -> Vec<GraphMemo> {
    let mut by_id: HashMap<i32, GraphMemo> = HashMap::new();
    for memo in memos {
        let title = if memo.title.trim().is_empty() {
            normalize_title(&memo.text)
        } else {
            normalize_title(&memo.title)
        };
        by_id.insert(
            memo.id,
            GraphMemo {
                id: memo.id,
                title,
                text: memo.text.clone(),
            },
        );
    }
    let mut normalized: Vec<GraphMemo> = by_id.into_values().collect();
    normalized.sort_by_key(|memo| memo.id);
    normalized
}

fn normalize_title(raw: &str) -> String {
    let first_line = raw
        .split('\n')
        .next()
        .unwrap_or(raw)
        .split('\r')
        .next()
        .unwrap_or(raw);
    let title = strip_heading(first_line).trim();
    if title.is_empty() {
        "(untitled memo)".to_string()
    } else {
        title.to_string()
    }
}

fn strip_heading(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut hashes = 0;
    while hashes < bytes.len() && bytes[hashes] == b'#' {
        hashes += 1;
    }
    if hashes > 0
        && hashes < bytes.len()
        && line[hashes..]
            .chars()
            .next()
            .is_some_and(|c| c.is_whitespace())
    {
        &line[hashes..]
    } else {
        line
    }
}

fn extract_internal_links(text: &str, origin: Option<&str>) -> Vec<i32> {
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_FOOTNOTES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TASKLISTS);

    let mut ids = Vec::new();
    let mut seen = HashSet::new();
    for event in Parser::new_ext(text, options) {
        if let Event::Start(Tag::Link { dest_url, .. }) = event {
            if let Some(id) = memo_id_from_url(&dest_url, origin) {
                if seen.insert(id) {
                    ids.push(id);
                }
            }
        }
    }
    ids
}

fn memo_id_from_url(url: &str, origin: Option<&str>) -> Option<i32> {
    let path = if let Some(rest) = url.strip_prefix('/') {
        if rest.starts_with('/') {
            return None;
        }
        url
    } else {
        let origin = origin?.trim_end_matches('/');
        if origin.is_empty() || url.len() < origin.len() || !url.is_char_boundary(origin.len()) {
            return None;
        }
        if !url[..origin.len()].eq_ignore_ascii_case(origin) {
            return None;
        }
        let rest = &url[origin.len()..];
        if !rest.starts_with('/') {
            return None;
        }
        rest
    };

    let path = path.split(['?', '#']).next().unwrap_or(path);
    let rest = path.strip_prefix("/memo/")?;
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    if rest.is_empty() || rest.contains('/') {
        return None;
    }
    rest.parse::<i32>().ok()
}

fn escape_dot(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '"' | '\\' => {
                escaped.push('\\');
                escaped.push(c);
            }
            '\n' => escaped.push_str("\\n"),
            '\r' => {}
            _ => escaped.push(c),
        }
    }
    escaped
}

fn empty_svg() -> String {
    "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1\" height=\"1\" viewBox=\"0 0 1 1\" role=\"img\" aria-label=\"Memo link graph\"></svg>".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graph_nodes_are_memo_titles_and_edges_are_directed_internal_links() {
        let json = r###"[
            {"id": 1, "text": "# Alpha\n[Beta](/memo/2)\n[outside](https://example.com/x)"},
            {"id": 2, "text": "# Beta\n[Alpha](https://organizator.ro/memo/1)"},
            {"id": 3, "text": "## Gamma\n[Alpha](/memo/1)"}
        ]"###;
        let svg = memo_graph_svg_from_json(json, Some("https://organizator.ro"));

        assert!(svg.starts_with("<svg "));
        assert!(svg.contains(">Alpha</text>"));
        assert!(svg.contains(">Beta</text>"));
        assert!(svg.contains(">Gamma</text>"));
        // Alpha <-> Beta are two directed edges; Gamma -> Alpha is the third.
        assert_eq!(svg.matches("class=\"edge\"").count(), 3);
        assert!(!svg.contains("example.com"));
    }

    #[test]
    fn graph_ignores_external_and_unknown_memo_links() {
        let json = r###"[
            {"id": 1, "text": "# A\n[web](https://example.com/x) [other](https://pillow.organizator.ro/memo/2) [missing](/memo/99)"},
            {"id": 2, "text": "# B\n[anchor](#section)"}
        ]"###;
        let svg = memo_graph_svg_from_json(json, Some("https://organizator.ro"));

        assert!(svg.contains(">A</text>"));
        assert!(svg.contains(">B</text>"));
        assert!(!svg.contains("class=\"edge\""));
    }

    #[test]
    fn graph_escapes_title_markup_and_handles_empty_input() {
        let memo = GraphMemo {
            id: 1,
            title: String::new(),
            text: "# A & <B>\nbody".to_string(),
        };
        let svg = memo_graph_svg(&[memo], None);
        assert!(svg.contains("A &amp; &lt;B&gt;"));
        assert!(!memo_graph_svg(&[], None).is_empty());
    }

    #[test]
    fn graph_keeps_only_the_component_of_the_current_memo() {
        let json = r###"[
            {"id": 1, "text": "# One\n[Two](/memo/2)"},
            {"id": 2, "text": "# Two\n[Three](/memo/3)"},
            {"id": 3, "text": "# Three"},
            {"id": 4, "text": "# Four\n[Five](/memo/5)"},
            {"id": 5, "text": "# Five"}
        ]"###;

        let svg = memo_graph_svg_from_json_for_memo(json, None, Some(2));

        assert!(svg.contains(">One</text>"));
        assert!(svg.contains(">Two</text>"));
        assert!(svg.contains(">Three</text>"));
        assert!(!svg.contains(">Four</text>"));
        assert!(!svg.contains(">Five</text>"));
        assert_eq!(svg.matches("class=\"node current\"").count(), 1);
        // Both edges touching the component are kept, including the incoming one.
        assert_eq!(svg.matches("class=\"edge\"").count(), 2);
    }

    #[test]
    fn search_graph_keeps_components_with_two_or_more_nodes() {
        let json = r###"[
            {"id": 1, "text": "# One\n[Two](/memo/2)"},
            {"id": 2, "text": "# Two"},
            {"id": 3, "text": "# Alone"},
            {"id": 4, "text": "# Four\n[Five](/memo/5)"},
            {"id": 5, "text": "# Five\n[Self](/memo/5)"},
            {"id": 6, "text": "# Self only\n[Self](/memo/6)"}
        ]"###;

        let svg = memo_links_graph_svg_from_json(json, None);

        assert!(svg.contains(">One</text>"));
        assert!(svg.contains(">Two</text>"));
        assert!(svg.contains(">Four</text>"));
        assert!(svg.contains(">Five</text>"));
        assert!(!svg.contains(">Alone</text>"));
        assert!(!svg.contains(">Self only</text>"));
        // One -> Two, Four -> Five and Five -> Self/Five.
        assert_eq!(svg.matches("class=\"edge\"").count(), 3);
    }

    #[test]
    fn search_graph_is_empty_when_nothing_has_a_second_node() {
        let json = r###"[
            {"id": 1, "text": "# Alone"},
            {"id": 2, "text": "# Also alone\n[Self](/memo/2)"}
        ]"###;

        assert!(memo_links_graph_svg_from_json(json, None).is_empty());
    }
}
