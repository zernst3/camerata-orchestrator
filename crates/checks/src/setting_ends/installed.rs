//! The packages a repository names in its manifests, of npm and of Python.

use std::collections::BTreeSet;

use crate::client_server::server::packages::Packages;
use crate::extract::nesting::toml_guard;

/// The names in small letters, those of Python with `-` for `_` and `.`.
pub(crate) fn read(files: &[(String, String)], packages: &Packages) -> BTreeSet<String> {
    let of_node = packages.all().iter();
    let of_node = of_node.flat_map(|p| p.uses.iter());
    let mut found: BTreeSet<String> = of_node.map(|name| name.to_ascii_lowercase()).collect();
    for (path, text) in files {
        let file = path.rsplit('/').next().unwrap_or(path);
        let is_list = file.ends_with(".txt")
            && (file.starts_with("requirements") || path.contains("requirements/"));
        match file {
            "pyproject.toml" | "Pipfile" => found.extend(of_toml(text)),
            "setup.py" | "setup.cfg" => found.extend(of_setup(text)),
            _ if is_list => {
                let lines = text.lines().map(str::trim);
                found.extend(
                    lines
                        .filter(|l| !l.starts_with(['#', '-']))
                        .map(python_name),
                );
            }
            _ => {}
        }
    }
    found.remove("");
    found
}

/// The tables and lists of `pyproject.toml` and a `Pipfile` that name packages.
fn of_toml(text: &str) -> Vec<String> {
    let Ok(table) = toml_guard::parse_table(text) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    let mut open: Vec<(bool, &str, &toml::Value)> = table
        .iter()
        .map(|(key, value)| (false, key.as_str(), value))
        .collect();
    while let Some((is_inside, key, value)) = open.pop() {
        let is_list = matches!(
            key,
            "dependencies"
                | "optional-dependencies"
                | "dependency-groups"
                | "dev-dependencies"
                | "packages"
                | "dev-packages"
        );
        match value {
            toml::Value::Table(inner) => {
                if is_list {
                    // `[tool.poetry.dependencies]`: the keys are the names.
                    found.extend(
                        inner
                            .iter()
                            .filter(|(_, v)| !v.is_array())
                            .map(|(k, _)| python_name(k)),
                    );
                }
                open.extend(
                    inner
                        .iter()
                        .map(|(k, v)| (is_list || is_inside, k.as_str(), v)),
                );
            }
            // `packages = ["src/shop"]` are the project's own folders.
            toml::Value::Array(all) if (is_list || is_inside) && key != "packages" => {
                found.extend(all.iter().filter_map(|v| v.as_str()).map(python_name));
            }
            _ => {}
        }
    }
    found
}

/// What stands behind `install_requires` and `extras_require`: a list in `setup.py`, indented lines
/// in `setup.cfg`.
fn of_setup(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for part in text.split("_require").skip(1) {
        let part = part.trim_start_matches('s');
        let mut open = 0_i32;
        let is_code = part.trim_start_matches([' ', '=']).starts_with(['[', '{']);
        for (i, line) in part.lines().enumerate() {
            let is_inside = if is_code {
                open > 0
            } else {
                line.starts_with([' ', '\t'])
            };
            if i > 0 && !is_inside {
                break;
            }
            // The list ends in this line, and other arguments may follow.
            let count = |sign: [char; 2]| i32::try_from(line.matches(sign).count()).unwrap_or(0);
            open += count(['[', '{']) - count([']', '}']);
            let line = match (is_code && open <= 0, line.rfind([']', '}'])) {
                (true, Some(end)) => &line[..end],
                _ => line,
            };
            match is_code {
                true => found.extend(line.split(['"', '\'']).skip(1).step_by(2).map(python_name)),
                false => found.push(python_name(line.trim())),
            }
        }
    }
    found
}

/// The name in `Flask-SQLAlchemy[async]>=3`.
fn python_name(text: &str) -> String {
    text.chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .map(|c| match c {
            '_' | '.' => '-',
            c => c.to_ascii_lowercase(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(path: &str, text: &str) -> Vec<String> {
        let files = [(path.to_string(), text.to_string())];
        read(&files, &Packages::read(&files)).into_iter().collect()
    }

    #[test]
    fn the_packages_of_every_manifest_are_found_and_its_own_name_is_none() {
        let two = ["acme-mail", "uvicorn"];
        for (path, text) in [
            ("package.json", r#"{"name":"shop","dependencies":{"acme-mail":"1","uvicorn":"1"}}"#),
            ("requirements.txt", "# x\n-r more.txt\nAcme_Mail==1.0\nuvicorn[standard]>=0.2\n"),
            ("requirements/base.txt", "acme.mail\nuvicorn\n"),
            (
                "pyproject.toml",
                "[project]\nname = \"shop\"\ndependencies = [\"acme-mail>=1\"]\n[project.optional-dependencies]\nweb = [\"uvicorn[standard]\"]\n",
            ),
            (
                "pyproject.toml",
                "[tool.poetry]\nname = \"shop\"\n[tool.poetry.dependencies]\nacme-mail = \"1\"\n[tool.poetry.group.dev.dependencies]\nuvicorn = { version = \"1\" }\n",
            ),
            (
                "pyproject.toml",
                "[dependency-groups]\ndev = [\"acme-mail\", \"uvicorn\"]\n[tool.ruff]\nselect = [\"E\"]\n",
            ),
            ("Pipfile", "[packages]\nacme-mail = \"*\"\nuvicorn = \"*\"\n"),
            (
                "setup.py",
                "setup(name='shop', install_requires=[\n  'acme-mail',\n  'uvicorn[standard]>1',\n], zip_safe=False, keywords='x')\n",
            ),
            (
                "setup.cfg",
                "[metadata]\nname = shop\n[options]\ninstall_requires =\n    acme-mail\n    uvicorn>1\nzip_safe = no\n",
            ),
        ] {
            assert_eq!(names(path, text), two, "{path}: {text}");
        }
    }
}
