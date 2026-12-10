use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub line: usize,
    pub column: usize,
    pub message: String,
    pub warning: bool,
}

pub fn inspect(path: &Path, source: &str) -> Vec<Problem> {
    let extension = path
        .extension()
        .and_then(|part| part.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let language = match extension.as_str() {
        "js" | "jsx" | "cjs" | "mjs" => tree_sitter_javascript::LANGUAGE,
        "ts" | "mts" | "cts" => tree_sitter_typescript::LANGUAGE_TYPESCRIPT,
        "tsx" => tree_sitter_typescript::LANGUAGE_TSX,
        "rs" => tree_sitter_rust::LANGUAGE,
        "py" | "pyi" => tree_sitter_python::LANGUAGE,
        "json" => {
            return serde_json::from_str::<serde_json::Value>(
                source.trim_start_matches('\u{feff}'),
            )
            .err()
            .map(|error| Problem {
                line: error.line().saturating_sub(1),
                column: error.column().saturating_sub(1),
                message: error.to_string(),
                warning: false,
            })
            .into_iter()
            .collect();
        }
        "toml" => {
            return source
                .parse::<toml_edit::DocumentMut>()
                .err()
                .map(|error| {
                    let before = source
                        .get(..error.span().map_or(0, |span| span.start))
                        .unwrap_or("");
                    Problem {
                        line: before.bytes().filter(|byte| *byte == b'\n').count(),
                        column: before.rsplit('\n').next().map_or(0, str::len),
                        message: error.message().to_owned(),
                        warning: false,
                    }
                })
                .into_iter()
                .collect();
        }
        _ => return Vec::new(),
    };
    let mut parser = tree_sitter::Parser::new();
    if parser.set_language(&language.into()).is_err() {
        return Vec::new();
    }
    let Some(tree) = parser.parse(source, None) else {
        return Vec::new();
    };
    let mut queue = vec![tree.root_node()];
    let mut problems = Vec::new();
    let js_family = matches!(
        extension.as_str(),
        "js" | "jsx" | "cjs" | "mjs" | "ts" | "mts" | "cts" | "tsx"
    );
    while let Some(node) = queue.pop() {
        if problems.len() == 100 {
            break;
        }
        if !node.has_error() && !js_family {
            continue;
        }
        if node.is_error() || node.is_missing() {
            let position = node.start_position();
            let message = if node.is_missing() {
                format!("Expected {}", node.kind())
            } else {
                "Invalid syntax".into()
            };
            problems.push(Problem {
                line: position.row,
                column: position.column,
                message,
                warning: false,
            });
            continue;
        }
        if js_family && node.kind() == "debugger_statement" {
            let position = node.start_position();
            problems.push(Problem {
                line: position.row,
                column: position.column,
                message: "Remove the debugger statement before shipping.".into(),
                warning: true,
            });
            continue;
        }
        for index in (0..node.child_count()).rev() {
            if let Some(child) = node.child(index as u32) {
                queue.push(child);
            }
        }
    }
    problems
}

pub fn eslint(root: &Path, path: &Path, source: &str) -> Result<Vec<Problem>, String> {
    use std::{
        io::Write,
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };

    let eslint = root
        .join("node_modules")
        .join("eslint")
        .join("bin")
        .join("eslint.js");
    if !eslint.is_file() {
        return Err("This project has no local ESLint installation. Live syntax diagnostics are available in Problems.".into());
    }
    let node = crate::agents::locate("node").ok_or("Node.js was not found on PATH.")?;
    let mut child = Command::new(node)
        .current_dir(root)
        .creation_flags(crate::runtime::NO_WINDOW)
        .arg(eslint)
        .args(["--format", "json", "--stdin", "--stdin-filename"])
        .arg(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| error.to_string())?;
    let result = child
        .stdin
        .take()
        .ok_or("Could not open ESLint input.")?
        .write_all(source.as_bytes());
    let output = child
        .wait_with_output()
        .map_err(|error| error.to_string())?;
    let findings: Vec<serde_json::Value> =
        serde_json::from_slice(&output.stdout).map_err(|_| {
            let error = String::from_utf8_lossy(&output.stderr);
            error
                .lines()
                .find(|line| !line.trim().is_empty())
                .unwrap_or("ESLint did not return diagnostics.")
                .to_owned()
        })?;
    result.map_err(|error| error.to_string())?;
    Ok(findings
        .into_iter()
        .filter_map(|file| file["messages"].as_array().cloned())
        .flatten()
        .filter_map(|issue| {
            Some(Problem {
                line: issue["line"].as_u64().unwrap_or(1).saturating_sub(1) as usize,
                column: issue["column"].as_u64().unwrap_or(1).saturating_sub(1) as usize,
                message: issue["message"].as_str()?.to_owned(),
                warning: issue["severity"].as_u64() == Some(1),
            })
        })
        .take(100)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostics_point_to_invalid_code_and_accept_fixed_text() {
        let path = Path::new("fixture.tsx");
        let problems = inspect(path, "const valid = 42;\nconst bad = @;");
        assert!(problems.iter().any(|problem| problem.line == 1));
        assert!(inspect(path, "const valid = 42;\nconst good = <span />;").is_empty());
        assert!(
            inspect(path, "debugger;")
                .iter()
                .any(|problem| problem.warning)
        );
    }
}
