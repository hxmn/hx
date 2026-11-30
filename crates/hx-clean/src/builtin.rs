//! The built-in rule table (ADR-0004, plan Appendix C). Order matters: the
//! first matching rule wins.

use crate::rules::Rule;

struct Builtin {
    name: &'static str,
    dirs: &'static [&'static str],
    markers: &'static [&'static str],
    inner_markers: &'static [&'static str],
}

const BUILTIN: &[Builtin] = &[
    Builtin {
        name: "rust",
        dirs: &["target"],
        markers: &["Cargo.toml"],
        inner_markers: &[],
    },
    Builtin {
        name: "maven",
        dirs: &["target"],
        markers: &["pom.xml"],
        inner_markers: &[],
    },
    Builtin {
        name: "sbt",
        dirs: &["target"],
        markers: &["build.sbt"],
        inner_markers: &[],
    },
    Builtin {
        name: "gradle",
        dirs: &["build", ".gradle"],
        markers: &[
            "build.gradle",
            "build.gradle.kts",
            "settings.gradle",
            "settings.gradle.kts",
        ],
        inner_markers: &[],
    },
    Builtin {
        name: "node",
        dirs: &[
            "node_modules",
            ".next",
            ".nuxt",
            ".svelte-kit",
            ".turbo",
            ".parcel-cache",
            ".angular",
        ],
        markers: &["package.json"],
        inner_markers: &[],
    },
    Builtin {
        name: "python-venv",
        dirs: &[".venv", "venv"],
        markers: &[],
        inner_markers: &["pyvenv.cfg"],
    },
    Builtin {
        name: "python-cache",
        dirs: &[
            ".pytest_cache",
            ".mypy_cache",
            ".ruff_cache",
            ".tox",
            ".nox",
        ],
        markers: &[
            "pyproject.toml",
            "setup.py",
            "setup.cfg",
            "requirements.txt",
            "tox.ini",
            "noxfile.py",
        ],
        inner_markers: &["CACHEDIR.TAG"],
    },
    Builtin {
        name: "go",
        dirs: &["vendor"],
        markers: &["go.mod"],
        inner_markers: &[],
    },
    Builtin {
        name: "php-composer",
        dirs: &["vendor"],
        markers: &["composer.json"],
        inner_markers: &[],
    },
    Builtin {
        name: "zig",
        dirs: &[".zig-cache", "zig-cache", "zig-out"],
        markers: &["build.zig"],
        inner_markers: &[],
    },
    Builtin {
        name: "cmake",
        dirs: &[
            "build",
            "cmake-build-debug",
            "cmake-build-release",
            "cmake-build-relwithdebinfo",
            "cmake-build-minsizerel",
        ],
        markers: &[],
        inner_markers: &["CMakeCache.txt"],
    },
    Builtin {
        name: "dotnet",
        dirs: &["bin", "obj"],
        markers: &["*.csproj", "*.fsproj", "*.vbproj"],
        inner_markers: &[],
    },
    Builtin {
        name: "swift",
        dirs: &[".build"],
        markers: &["Package.swift"],
        inner_markers: &[],
    },
    Builtin {
        name: "elixir",
        dirs: &["_build", "deps"],
        markers: &["mix.exs"],
        inner_markers: &[],
    },
    Builtin {
        name: "haskell",
        dirs: &["dist-newstyle", ".stack-work"],
        markers: &["*.cabal", "cabal.project", "stack.yaml", "package.yaml"],
        inner_markers: &[],
    },
    Builtin {
        name: "terraform",
        dirs: &[".terraform"],
        markers: &["*.tf"],
        inner_markers: &[],
    },
    Builtin {
        name: "dart",
        dirs: &[".dart_tool", "build"],
        markers: &["pubspec.yaml"],
        inner_markers: &[],
    },
    Builtin {
        name: "ocaml-dune",
        dirs: &["_build"],
        markers: &["dune-project"],
        inner_markers: &[],
    },
    Builtin {
        name: "direnv",
        dirs: &[".direnv"],
        markers: &[".envrc"],
        inner_markers: &[],
    },
];

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

pub(crate) fn rules() -> Vec<Rule> {
    BUILTIN
        .iter()
        .map(|b| Rule {
            name: b.name.to_string(),
            dirs: strings(b.dirs),
            markers: strings(b.markers),
            inner_markers: strings(b.inner_markers),
        })
        .collect()
}

pub(crate) fn names() -> impl Iterator<Item = &'static str> {
    BUILTIN.iter().map(|b| b.name)
}
