use std::fs;
use std::process::Command;
use std::time::{Duration, SystemTime};

use super::Run;
use super::scratch::Scratch;

const KEYS: &str = "paths.root, paths.state, paths.cache, paths.temp, terminal.escape, terminal.spin, terminal.spin_after, store.seal_at, store.seal_after, \
                    store.compression, store.tear_budget, store.wait, store.poll, follow, exclude, remember.editor, remember.look.old_after, pages.size, pages.timeout, pages.poll, pages.redirects, pages.html.depth, pages.pdf.program, pages.pdf.column_gap, pages.pdf.column_share, pages.look.headings_listed, pages.look.navigation_lines, read.budget, read.outline_width, \
                    read.matches_listed, cite.least_words, cite.hint_width, tag.cap, search.chunk_tokens, search.chunk_overlap, search.workers, \
                    search.index_memory, search.merge_deleted_percent, search.entry_tries, search.label_batch, search.list_limit, recall.budget, recall.notes_budget, recall.conversations_budget, recall.candidates, recall.cap, recall.record_cap, recall.copy_share, recall.copy_words, recall.question_words, recall.languages, recall.bm25_k1, recall.bm25_b, recall.read_batch, recall.typo_terms, recall.typo_letters, recall.typo_max_letters, recall.typo_two_edits, recall.pair_weight, digest.markdown.most, digest.markdown.floor, digest.session.most, digest.session.floor, digest.session.old_after, digest.session.subagents, digest.session.parts, digest.note.most, digest.note.floor, digest.note.width, digest.conversation.most, digest.conversation.floor, digest.summary.enabled, digest.candidates, digest.query, digest.not_in, digest.wait, digest.input, digest.agy.tail, digest.log.enabled, llm.provider, llm.response, llm.timeout, llm.poll, llm.anthropic.model, llm.anthropic.via, llm.anthropic.api.endpoint, llm.anthropic.api.version, llm.anthropic.api.key_env, llm.anthropic.api.key_command, llm.anthropic.api.headers, llm.anthropic.api.extra, llm.anthropic.tool.program, llm.anthropic.tool.effort, llm.anthropic.tool.arguments, llm.anthropic.tool.inherit, llm.anthropic.tool.environment, llm.anthropic.tool.project_files, llm.openai.model, llm.openai.via, llm.openai.api.endpoint, llm.openai.api.key_env, llm.openai.api.key_command, llm.openai.api.headers, llm.openai.api.extra, llm.openai.tool.program, llm.openai.tool.effort, llm.openai.tool.arguments, llm.openai.tool.inherit, llm.openai.tool.environment, llm.openai.tool.home, llm.openai.tool.system_files, derive.enabled, derive.in, derive.not_in, derive.all, derive.instructions, derive.quiet, derive.window, derive.passage, derive.passage_head, derive.earlier, derive.names, derive.answer_tokens, derive.calls, derive.at_once, derive.at_once_start, derive.at_once_step, derive.retries, derive.retry_wait, derive.retry_factor, derive.retry_limit, derive.tries, derive.failures, derive.tags.enabled, derive.tags.pick, derive.tags.instruction, derive.tags.model, derive.tags.most, derive.tags.notes, derive.summary.enabled, derive.summary.instruction, derive.summary.most, derive.summary.window, derive.summary.least, setup.plugin, setup.notes, setup.suggest, setup.claude.enabled, setup.claude.program, setup.codex.enabled, setup.codex.program, setup.agy.enabled, setup.agy.program, setup.timer.logs, setup.key.service, setup.complete.most, setup.complete.names, setup.timer.path, setup.refresh.every, setup.derive.every, setup.wait, setup.poll, markdown.heading_width, session.unpack_floor, session.unpack_ratio, session.unpack_window, session.wide_fields, conversation.name_width, conversation.quote_width";

#[test]
fn each_key_shows_the_source_that_won_a_variable_over_the_file_over_the_default() {
    let scratch = Scratch::new("precedence");
    let config = scratch.config(
        "[paths]\nstate = \"~/state\"\n\n[store]\nseal_at = \"16 MiB\"\ncompression = 12\n",
    );
    let run = scratch.run_with(&["config"], &[("BILBO_STORE_COMPRESSION", "3")]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr, "");
    assert_eq!(
        run.stdout,
        format!(
            "paths.root = \"{root}\" (BILBO_HOME)\n\
             paths.state = \"{home}/state\" ({config}:2)\n\
             paths.cache = \"{cache}/bilbo\" (default)\n\
             paths.temp = \"/tmp\" (default)\n\
             terminal.escape = \"50ms\" (default)\n\
             terminal.spin = \"100ms\" (default)\n\
             terminal.spin_after = \"500ms\" (default)\n\
             store.seal_at = \"16 MiB\" ({config}:5)\n\
             store.seal_after = \"60m\" (default)\n\
             store.compression = 3 (BILBO_STORE_COMPRESSION)\n\
             store.tear_budget = 4 (default)\n\
             store.wait = \"10s\" (default)\n\
             store.poll = \"20ms\" (default)\n\
             follow = [{{ path = \"{home}/.claude/projects\", kind = \"session\" }}, \
             {{ path = \"{home}/.codex/sessions\", kind = \"session\" }}, \
             {{ path = \"{home}/.gemini/antigravity-cli/brain\", kind = \"session\" }}] (default)\n\
             exclude = [] (default)\n\
             remember.editor = \"\" (default)\n\
             remember.look.old_after = \"24h\" (default)\n\
             pages.size = \"16 MiB\" (default)\n\
             pages.timeout = \"1m\" (default)\n\
             pages.poll = \"5ms\" (default)\n\
             pages.redirects = 10 (default)\n\
             pages.html.depth = 128 (default)\n\
             pages.pdf.program = \"pdftotext\" (default)\n\
             pages.pdf.column_gap = 4 (default)\n\
             pages.pdf.column_share = 0.3 (default)\n\
             pages.look.headings_listed = 10 (default)\n\
             pages.look.navigation_lines = 5 (default)\n\
             read.budget = 7000 (default)\n\
             read.outline_width = 100 (default)\n\
             read.matches_listed = 5 (default)\n\
             cite.least_words = 6 (default)\n\
             cite.hint_width = 300 (default)\n\
             tag.cap = 32 (default)\n\
             search.chunk_tokens = 512 (default)\n\
             search.chunk_overlap = 64 (default)\n\
             search.workers = 0 (default)\n\
             search.index_memory = \"64 MiB\" (default)\n\
             search.merge_deleted_percent = 20 (default)\n\
             search.entry_tries = 3 (default)\n\
             search.label_batch = 512 (default)\n\
             search.list_limit = \"64 MiB\" (default)\n\
             recall.budget = 4000 (default)\n\
             recall.notes_budget = 2500 (default)\n\
             recall.conversations_budget = 1000 (default)\n\
             recall.candidates = 400 (default)\n\
             recall.cap = 0 (default)\n\
             recall.record_cap = 2 (default)\n\
             recall.copy_share = 0.5 (default)\n\
             recall.copy_words = 5 (default)\n\
             recall.question_words = [\"what\", \"did\", \"we\", \"should\", \"how\", \"anything\"] (default)\n\
             recall.languages = [\"pt\"] (default)\n\
             recall.bm25_k1 = 1.2 (default)\n\
             recall.bm25_b = 0.75 (default)\n\
             recall.read_batch = 4096 (default)\n\
             recall.typo_terms = 3 (default)\n\
             recall.typo_letters = 4 (default)\n\
             recall.typo_max_letters = 64 (default)\n\
             recall.typo_two_edits = 8 (default)\n\
             recall.pair_weight = 0.25 (default)\n\
             digest.markdown.most = 6 (default)\n\
             digest.markdown.floor = 8 (default)\n\
             digest.session.most = 6 (default)\n\
             digest.session.floor = 12 (default)\n\
             digest.session.old_after = \"30d\" (default)\n\
             digest.session.subagents = false (default)\n\
             digest.session.parts = false (default)\n\
             digest.note.most = 6 (default)\n\
             digest.note.floor = 8 (default)\n\
             digest.note.width = 300 (default)\n\
             digest.conversation.most = 2 (default)\n\
             digest.conversation.floor = 12 (default)\n\
             digest.summary.enabled = true (default)\n\
             digest.candidates = 1000 (default)\n\
             digest.query = 2000 (default)\n\
             digest.not_in = [] (default)\n\
             digest.wait = \"1s\" (default)\n\
             digest.input = \"4 MiB\" (default)\n\
             digest.agy.tail = \"1 MiB\" (default)\n\
             digest.log.enabled = true (default)\n\
             llm.provider = \"\" (default)\n\
             llm.response = \"4 MiB\" (default)\n\
             llm.timeout = \"5m\" (default)\n\
             llm.poll = \"5ms\" (default)\n\
             llm.anthropic.model = \"claude-sonnet-5-5\" (default)\n\
             llm.anthropic.via = \"api\" (default)\n\
             llm.anthropic.api.endpoint = \"https://api.anthropic.com/v1/messages\" (default)\n\
             llm.anthropic.api.version = \"2026-10-21\" (default)\n\
             llm.anthropic.api.key_env = \"ANTHROPIC_API_KEY\" (default)\n\
             llm.anthropic.api.key_command = [] (default)\n\
             llm.anthropic.api.headers = {{}} (default)\n\
             llm.anthropic.api.extra = {{}} (default)\n\
             llm.anthropic.tool.program = \"claude\" (default)\n\
             llm.anthropic.tool.effort = \"medium\" (default)\n\
             llm.anthropic.tool.arguments = [\"-p\", \"--model\", \"{{model}}\", \"--effort\", \"{{effort}}\", \"--output-format\", \"json\", \"--tools\", \"\", \"--disable-slash-commands\", \"--strict-mcp-config\", \"--setting-sources\", \"project\", \"--settings\", \"{{\\\"disableAllHooks\\\": true}}\", \"--no-session-persistence\", \"--safe-mode\", \"--system-prompt\", \"{{instruction}}\"] (default)\n\
             llm.anthropic.tool.inherit = [\"HOME\", \"USER\", \"PATH\", \"TMPDIR\"] (default)\n\
             llm.anthropic.tool.environment = {{ DISABLE_PROMPT_CACHING = \"1\", LANG = \"en_US.UTF-8\" }} (default)\n\
             llm.anthropic.tool.project_files = [\"CLAUDE.md\", \"CLAUDE.local.md\", \"AGENTS.md\", \".mcp.json\", \".claude/CLAUDE.md\", \".claude/rules\", \".claude/skills\", \".claude/commands\", \".claude/settings.json\", \".claude/settings.local.json\"] (default)\n\
             llm.openai.model = \"gpt-6.1-sol\" (default)\n\
             llm.openai.via = \"api\" (default)\n\
             llm.openai.api.endpoint = \"https://api.openai.com/v1/responses\" (default)\n\
             llm.openai.api.key_env = \"OPENAI_API_KEY\" (default)\n\
             llm.openai.api.key_command = [] (default)\n\
             llm.openai.api.headers = {{}} (default)\n\
             llm.openai.api.extra = {{}} (default)\n\
             llm.openai.tool.program = \"codex\" (default)\n\
             llm.openai.tool.effort = \"medium\" (default)\n\
             llm.openai.tool.arguments = [\"exec\", \"--json\", \"--ephemeral\", \"--ignore-user-config\", \"--ignore-rules\", \"--skip-git-repo-check\", \"--strict-config\", \"-s\", \"read-only\", \"-m\", \"{{model}}\", \"-c\", \"model_catalog_json=\\\"{{catalog}}\\\"\", \"-c\", \"model_instructions_file=\\\"{{instruction}}\\\"\", \"-c\", \"model_reasoning_effort=\\\"{{effort}}\\\"\", \"--disable\", \"shell_tool\", \"--disable\", \"unified_exec\", \"--disable\", \"view_image\", \"--disable\", \"sleep_tool\", \"--disable\", \"apps\", \"--disable\", \"plugins\", \"--disable\", \"tool_suggest\", \"--disable\", \"hooks\", \"--disable\", \"image_generation\", \"--disable\", \"goals\", \"--disable\", \"shell_snapshot\", \"--disable\", \"incremental_tools\", \"--disable\", \"unbounded_connection_retries\", \"-c\", \"agents.enabled=false\", \"-c\", \"tools.experimental_request_user_input.enabled=false\", \"-c\", \"web_search=\\\"disabled\\\"\", \"-c\", \"cloud.skills.enabled=false\", \"-c\", \"skills.include_instructions=false\", \"-c\", \"skills.bundled.enabled=false\", \"-c\", \"include_environment_context=false\", \"-c\", \"include_permissions_instructions=false\", \"-c\", \"include_apps_instructions=false\", \"-c\", \"include_collaboration_mode_instructions=false\", \"-c\", \"project_doc_max_bytes=0\", \"-c\", \"project_root_markers=[]\", \"-c\", \"history.persistence=\\\"none\\\"\", \"-c\", \"analytics.enabled=false\", \"-c\", \"otel.metrics_exporter=\\\"none\\\"\", \"-\"] (default)\n\
             llm.openai.tool.inherit = [\"PATH\", \"TMPDIR\"] (default)\n\
             llm.openai.tool.environment = {{}} (default)\n\
             llm.openai.tool.home = \"\" (default)\n\
             llm.openai.tool.system_files = [\"/etc/codex/config.toml\", \"/etc/codex/managed_config.toml\", \"/etc/codex/requirements.toml\", \"/etc/codex/skills\", \"/Library/Managed Preferences/com.openai.codex.plist\", \"/Library/Managed Preferences/*/com.openai.codex.plist\"] (default)\n\
             derive.enabled = false (default)\n\
             derive.in = [] (default)\n\
             derive.not_in = [] (default)\n\
             derive.all = [] (default)\n\
             derive.instructions = {{}} (default)\n\
             derive.quiet = \"30m\" (default)\n\
             derive.window = 20000 (default)\n\
             derive.passage = 300 (default)\n\
             derive.passage_head = 0.5 (default)\n\
             derive.earlier = 3000 (default)\n\
             derive.names = 0.5 (default)\n\
             derive.answer_tokens = 16000 (default)\n\
             derive.calls = 20 (default)\n\
             derive.at_once = 4 (default)\n\
             derive.at_once_start = 1 (default)\n\
             derive.at_once_step = 1 (default)\n\
             derive.retries = 2 (default)\n\
             derive.retry_wait = \"30s\" (default)\n\
             derive.retry_factor = 2 (default)\n\
             derive.retry_limit = \"5m\" (default)\n\
             derive.tries = 3 (default)\n\
             derive.failures = 3 (default)\n\
             derive.tags.enabled = false (default)\n\
             derive.tags.pick = [] (default)\n\
             derive.tags.instruction = \"\" (default)\n\
             derive.tags.model = \"\" (default)\n\
             derive.tags.most = 3 (default)\n\
             derive.tags.notes = 6000 (default)\n\
             derive.summary.enabled = true (default)\n\
             derive.summary.instruction = \"\" (default)\n\
             derive.summary.most = 200 (default)\n\
             derive.summary.window = 20000 (default)\n\
             derive.summary.least = 100 (default)\n\
             setup.plugin = \"\" (default)\n\
             setup.notes = \"{home}/.local/share/bilbo/notes\" (default)\n\
             setup.suggest = [\"~/notes\", \"~/Notes\"] (default)\n\
             setup.claude.enabled = true (default)\n\
             setup.claude.program = \"claude\" (default)\n\
             setup.codex.enabled = true (default)\n\
             setup.codex.program = \"codex\" (default)\n\
             setup.agy.enabled = true (default)\n\
             setup.agy.program = \"agy\" (default)\n\
             setup.timer.logs = \"\" (default)\n\
             setup.key.service = \"bilbo\" (default)\n\
             setup.complete.most = 5 (default)\n\
             setup.complete.names = 2000 (default)\n\
             setup.timer.path = \"/usr/bin:/bin:/usr/sbin:/sbin\" (default)\n\
             setup.refresh.every = \"10m\" (default)\n\
             setup.derive.every = \"30m\" (default)\n\
             setup.wait = \"3m\" (default)\n\
             setup.poll = \"5ms\" (default)\n\
             markdown.heading_width = 100 (default)\n\
             session.unpack_floor = \"128 MiB\" (default)\n\
             session.unpack_ratio = 256 (default)\n\
             session.unpack_window = \"128 MiB\" (default)\n\
             session.wide_fields = 32 (default)\n\
             conversation.name_width = 80 (default)\n\
             conversation.quote_width = 60 (default)\n",
            root = scratch.path("store"),
            home = scratch.path("home"),
            cache = scratch.path("cache"),
        )
    );
    let bare = scratch.run(&["config", "store.seal_at"]);
    assert_eq!((bare.code, bare.stdout.as_str()), (0, "16 MiB\n"));
}

#[test]
fn a_bad_value_in_the_file_exits_2_naming_the_file_the_line_and_the_key() {
    let scratch = Scratch::new("bad_value");
    let config = scratch.config("[store]\n\nseal_at = \"0\"\n");
    scratch.write("a.md", "a\n");
    let notes = scratch.path("notes");
    for args in [&["config"][..], &["remember", &notes]] {
        let run = scratch.run(args);
        assert_eq!(run.code, 2, "{args:?}");
        assert_eq!(run.stdout, "", "{args:?}");
        assert_eq!(
            run.stderr,
            format!(
                "bilbo: {config}:3: store.seal_at must be between 1 MiB and 1 GiB, got \"0\"\n"
            ),
            "{args:?}"
        );
    }
    for folder in ["store", "state", "cache"] {
        assert!(!scratch.dir.join(folder).exists(), "{folder}");
    }
}

#[test]
fn a_language_bilbo_does_not_know_is_a_config_error() {
    let scratch = Scratch::new("unknown_language");
    let config = scratch.config("[recall]\nlanguages = [\"zxx\"]\n");
    let run = scratch.run(&["config"]);
    assert_eq!((run.code, run.stdout.as_str()), (2, ""));
    assert_eq!(
        run.stderr,
        format!(
            "bilbo: {config}:2: recall.languages must be a list of language codes bilbo knows, each once, got \"zxx\"\n"
        )
    );
}

#[test]
fn a_bad_file_value_exits_2_even_when_its_variable_is_set() {
    let scratch = Scratch::new("bad_value_with_variable");
    let config = scratch.config("[store]\n\nseal_at = \"0\"\n");
    let run = scratch.run_with(&["config"], &[("BILBO_STORE_SEAL_AT", "16 MiB")]);
    assert_eq!(run.code, 2);
    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        format!("bilbo: {config}:3: store.seal_at must be between 1 MiB and 1 GiB, got \"0\"\n")
    );
}

#[test]
fn a_scalar_key_written_as_a_table_exits_2_even_when_bilbo_home_is_set() {
    let scratch = Scratch::new("table_for_scalar");
    let config = scratch.config("[paths.root]\nunknown = 1\n");
    let run = scratch.run(&["config"]);
    assert_eq!(run.code, 2);
    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        format!(
            "bilbo: {config}:1: paths.root must be an absolute path or one starting with ~/, \
             got a table\n"
        )
    );
}

#[test]
fn a_tilde_value_with_no_home_exits_2_naming_its_file_line_and_key() {
    let scratch = Scratch::new("tilde_without_home");
    let config = scratch.config("[paths]\nroot = \"~/store\"\n");
    let run = scratch.run_without(&["config"], "HOME");
    assert_eq!(run.code, 2);
    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        format!("bilbo: {config}:2: paths.root needs HOME, which is not set\n")
    );
}

#[test]
fn paths_in_the_file_move_the_store_and_the_cache_when_bilbo_home_is_unset() {
    let scratch = Scratch::new("paths_from_file");
    let config = scratch.config(&format!(
        "[paths]\nroot = \"{}\"\ncache = \"{}\"\n",
        scratch.path("file-store"),
        scratch.path("file-cache")
    ));
    let run = scratch.run_without_home(&["config"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let lines: Vec<&str> = run.stdout.lines().collect();
    assert_eq!(
        lines[0],
        format!(
            "paths.root = \"{}\" ({config}:2)",
            scratch.path("file-store")
        )
    );
    assert_eq!(
        lines[2],
        format!(
            "paths.cache = \"{}\" ({config}:3)",
            scratch.path("file-cache")
        )
    );
    scratch.write("a.md", "a\n");
    let kept = scratch.run_without_home(&["remember", &scratch.path("notes")]);
    assert_eq!(kept.code, 0, "{}", kept.stderr);
    assert!(scratch.dir.join("file-cache/catalog.sqlite").exists());
    scratch.backdate(61);
    let sealing = scratch.run_without_home(&["remember", &scratch.path("notes")]);
    assert_eq!(sealing.code, 0, "{}", sealing.stderr);
    let sealed = fs::read_dir(scratch.dir.join("file-store"))
        .expect("the store the file names")
        .filter(|entry| {
            entry
                .as_ref()
                .expect("entry")
                .path()
                .extension()
                .is_some_and(|extension| extension == "seg")
        })
        .count();
    assert_eq!(sealed, 1);
    assert!(!scratch.dir.join("store").exists() && !scratch.dir.join("cache").exists());
}

#[test]
fn an_unknown_key_in_the_file_exits_2_and_lists_the_keys() {
    let scratch = Scratch::new("unknown_key");
    let config = scratch.config("[store]\nsealat = \"8 MiB\"\n");
    let run = scratch.run(&["config"]);
    assert_eq!(run.code, 2);
    assert_eq!(
        run.stderr,
        format!("bilbo: {config}:2: unknown key store.sealat; the keys are {KEYS}\n")
    );
}

#[test]
fn a_config_file_bilbo_config_names_must_exist() {
    let scratch = Scratch::new("missing_config");
    fs::remove_file(scratch.dir.join("config/config.toml")).expect("remove the config file");
    let run = scratch.run(&["config"]);
    assert_eq!(run.code, 2);
    assert_eq!(
        run.stderr,
        format!(
            "bilbo: BILBO_CONFIG names a file that does not exist: {}\n",
            scratch.path("config/config.toml")
        )
    );
}

#[test]
fn an_unknown_key_named_on_the_command_line_is_a_usage_error() {
    let scratch = Scratch::new("unknown_argument");
    let run = scratch.run(&["config", "store.sealat"]);
    assert_eq!(run.code, 2);
    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        format!(
            "bilbo: unknown key 'store.sealat'; the keys are {KEYS}\n\
             bilbo: usage: bilbo config [<key>]\n\
             bilbo:        bilbo config set <key> <value>\n\
             bilbo: see 'bilbo config --help'\n"
        )
    );
}

#[test]
fn help_and_the_version_need_no_valid_config_file() {
    let scratch = Scratch::new("help_broken");
    scratch.config("[store]\nseal_at = \"0\"\n");
    for args in [&["--help"][..], &["config", "--help"], &["--version"]] {
        let run = scratch.run(args);
        assert_eq!((run.code, run.stderr.as_str()), (0, ""), "{args:?}");
    }
}

#[test]
fn remember_works_with_every_folder_and_store_key_set_in_the_file() {
    let scratch = Scratch::new("keys_in_file");
    scratch.config(&format!(
        "[paths]\nstate = \"{}\"\n\n[store]\nseal_at = \"1 MiB\"\nseal_after = \"2m\"\ncompression = 3\ntear_budget = 2\n",
        scratch.path("elsewhere")
    ));
    scratch.write("a.md", "a\nb\n");
    let run = scratch.run(&["remember", &scratch.path("notes")]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout.lines().next(),
        Some("new 1, appended 0, new generation 0, unchanged 0, refused 0")
    );
    assert!(scratch.dir.join("elsewhere/open.seg").exists());
    assert!(!scratch.dir.join("state").exists());
    assert_eq!(scratch.segments(), 0);
    let at = SystemTime::now() - Duration::from_secs(3 * 60);
    let millis = at
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("after 1970")
        .as_millis();
    fs::write(
        scratch.dir.join("elsewhere/open.since"),
        format!("{millis}\n"),
    )
    .expect("backdate");
    assert_eq!(scratch.run(&["remember", &scratch.path("notes")]).code, 0);
    assert_eq!(scratch.segments(), 1, "3 minutes is past the file's 2m");
}

fn stored_bytes(stdout: &str) -> u64 {
    let totals = stdout.lines().nth(1).expect("a totals line");
    totals
        .rsplit("stored bytes ")
        .next()
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("no stored bytes in {totals:?}"))
}

fn compressible_note() -> String {
    let words = [
        "store", "note", "frame", "segment", "seal", "append", "catalog", "digest", "folder",
        "level", "budget", "reader", "writer", "record", "header", "payload",
    ];
    let mut state = 1_u32;
    (0..600)
        .map(|n| {
            let line: Vec<&str> = (0..9)
                .map(|_| {
                    state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                    words[(state >> 16) as usize % words.len()]
                })
                .collect();
            format!("line {n}: {}\n", line.join(" "))
        })
        .collect()
}

fn remember_stored_bytes(test: &str, config: &str) -> u64 {
    let scratch = Scratch::new(test);
    scratch.config(config);
    scratch.write("a.md", &compressible_note());
    let run = scratch.run(&["remember", &scratch.path("notes")]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    stored_bytes(&run.stdout)
}

#[test]
fn the_store_options_remember_uses_are_the_resolved_ones() {
    let fast = remember_stored_bytes("level_1", "[store]\ncompression = 1\n");
    let small = remember_stored_bytes("level_19", "[store]\ncompression = 19\n");
    assert!(
        fast > small,
        "level 1 stored {fast}, level 19 stored {small}"
    );
}

const ALPHABET: &[u8; 62] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";

fn remember_noisy_notes(test: &str, config: &str) -> Scratch {
    let scratch = Scratch::new(test);
    scratch.config(config);
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    for file in 0..7 {
        let text: String = (0..256 * 1024)
            .map(|n| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                match n % 64 {
                    63 => '\n',
                    _ => char::from(ALPHABET[(state % 62) as usize]),
                }
            })
            .collect();
        scratch.write(&format!("{file}.md"), &text);
    }
    let run = scratch.run(&["remember", &scratch.path("notes")]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    scratch
}

#[test]
fn seal_at_from_the_file_decides_when_the_store_seals_a_segment() {
    let small = remember_noisy_notes("seal_1_mib", "[store]\nseal_at = \"1 MiB\"\n");
    assert_eq!(
        small.segments(),
        1,
        "1 MiB seals during the run; the young rest stays open"
    );
    let default = remember_noisy_notes("seal_default", "");
    assert_eq!(default.segments(), 0);
    for scratch in [&small, &default] {
        let open = fs::metadata(scratch.dir.join("state/bilbo/open.seg")).expect("open.seg");
        assert!(open.len() > 12);
    }
}

#[test]
fn seal_after_from_the_file_decides_when_an_old_open_seg_is_sealed() {
    for (config, sealed) in [("[store]\nseal_after = \"5m\"\n", 1), ("", 0)] {
        let scratch = Scratch::new("seal_after");
        scratch.config(config);
        scratch.write("a.md", "a\n");
        assert_eq!(scratch.run(&["remember", &scratch.path("notes")]).code, 0);
        assert_eq!(scratch.segments(), 0, "{config:?}");
        scratch.backdate(10);
        assert_eq!(scratch.run(&["remember", &scratch.path("notes")]).code, 0);
        assert_eq!(scratch.segments(), sealed, "10 minutes against {config:?}");
    }
}

fn run_within(
    scratch: &Scratch,
    args: &[&str],
    extra: (&'static str, &str),
    limit: Duration,
) -> Run {
    scratch.run_within(args, &[extra], None, limit, None)
}

#[test]
fn a_config_path_that_is_not_a_regular_file_never_blocks_a_run() {
    let scratch = Scratch::new("config_fifo");
    let fifo = scratch.path("config/fifo");
    let made = Command::new("/usr/bin/mkfifo")
        .arg(&fifo)
        .status()
        .expect("mkfifo runs");
    assert!(made.success(), "mkfifo {fifo}");
    let limit = Duration::from_secs(20);
    for args in [&["--help"][..], &["--version"], &["help"]] {
        let run = run_within(&scratch, args, ("BILBO_CONFIG", &fifo), limit);
        assert_eq!((run.code, run.stderr.as_str()), (0, ""), "{args:?}");
    }
    let expected = format!("bilbo: cannot read {fifo}: not a regular file\n");
    for args in [&["config"][..], &["remember", &scratch.path("notes")]] {
        let run = run_within(&scratch, args, ("BILBO_CONFIG", &fifo), limit);
        assert_eq!(run.code, 2, "{args:?}");
        assert_eq!(run.stdout, "", "{args:?}");
        assert_eq!(run.stderr, expected, "{args:?}");
    }
}

#[test]
fn a_config_path_that_is_a_folder_is_not_a_regular_file_either() {
    let scratch = Scratch::new("config_folder");
    let folder = scratch.path("config");
    let run = scratch.run_with(&["config"], &[("BILBO_CONFIG", &folder)]);
    assert_eq!(run.code, 2);
    assert_eq!(
        run.stderr,
        format!("bilbo: cannot read {folder}: not a regular file\n")
    );
}

#[test]
fn a_search_key_out_of_range_is_a_config_error() {
    let scratch = Scratch::new("search_out_of_range");
    for (variable, value, allowed) in [
        ("BILBO_SEARCH_WORKERS", "65", "a whole number from 0 to 64"),
        (
            "BILBO_SEARCH_INDEX_MEMORY",
            "15 MiB",
            "between 16 MiB and 2 GiB",
        ),
        (
            "BILBO_SEARCH_MERGE_DELETED_PERCENT",
            "0",
            "a whole number from 1 to 100",
        ),
        (
            "BILBO_SEARCH_ENTRY_TRIES",
            "10",
            "a whole number from 1 to 9",
        ),
        (
            "BILBO_SEARCH_LIST_LIMIT",
            "512 KiB",
            "between 1 MiB and 2 GiB",
        ),
    ] {
        let run = scratch.run_with(&["config"], &[(variable, value)]);
        assert_eq!(run.code, 2, "{variable}");
        assert_eq!(run.stdout, "", "{variable}");
        assert_eq!(
            run.stderr,
            format!("bilbo: {variable} must be {allowed}, got \"{value}\"\n")
        );
    }
}

#[test]
fn a_config_value_with_a_bidirectional_control_prints_as_given_off_a_terminal() {
    let scratch = Scratch::new("bidi_value");
    let folder = scratch.dir.join("store\u{200f}");
    fs::create_dir(&folder).expect("a folder");
    let path = folder.to_str().expect("UTF-8");
    let run = scratch.run_with(&["config", "paths.root"], &[("BILBO_HOME", path)]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, format!("{path}\n"));
}

#[test]
fn config_set_then_config_shows_the_value_and_its_line() {
    let scratch = Scratch::new("e2e_config_set");
    let config = scratch.config("");
    let run = scratch.run(&["config", "set", "derive.quiet", "30m"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "");
    assert_eq!(run.stderr, format!("bilbo: set derive.quiet in {config}\n"));
    assert_eq!(
        fs::read_to_string(&config).expect("the file"),
        "[derive]\nquiet = \"30m\"\n"
    );
    let shown = scratch.run(&["config"]);
    assert!(
        shown
            .stdout
            .contains(&format!("derive.quiet = \"30m\" ({config}:2)\n")),
        "{}",
        shown.stdout
    );
    assert_eq!(scratch.run(&["config", "derive.quiet"]).stdout, "30m\n");
}

#[test]
fn config_set_on_a_linked_file_exits_2_and_prints_the_line() {
    let scratch = Scratch::new("e2e_config_linked");
    let config = scratch.config("");
    let managed = scratch.path("managed.toml");
    fs::write(&managed, "").expect("a target");
    fs::remove_file(&config).expect("unlink");
    std::os::unix::fs::symlink(&managed, &config).expect("a link");
    let run = scratch.run(&["config", "set", "derive.enabled", "true"]);
    assert_eq!(run.code, 2, "{}", run.stderr);
    assert_eq!(run.stdout, "derive.enabled = true\n");
    assert_eq!(
        run.stderr,
        format!(
            "bilbo: cannot set derive.enabled in {config}: it is a symbolic link; set it by hand:\n"
        )
    );
    assert_eq!(fs::read_to_string(&managed).expect("kept"), "");
}

#[test]
fn the_scratch_config_closes_both_providers() {
    let scratch = Scratch::new("closed-providers");
    for text in [
        "",
        "# llm.anthropic.api.endpoint and llm.openai.api.endpoint are set nowhere\n",
        "[llm.openai.api.extra]\nllm.anthropic.api.endpoint = \"unused\"\n",
    ] {
        let config = scratch.config(&super::scratch::closed(text));
        let run = scratch.run(&["config"]);
        assert_eq!(run.code, 0, "{}", run.stderr);
        let endpoints: Vec<&str> = run
            .stdout
            .lines()
            .filter(|line| line.contains(".api.endpoint = "))
            .collect();
        assert_eq!(
            endpoints,
            [
                format!("llm.anthropic.api.endpoint = \"http://127.0.0.1:9/\" ({config}:1)"),
                format!("llm.openai.api.endpoint = \"http://127.0.0.1:9/\" ({config}:2)"),
            ],
            "{text:?}"
        );
    }
}

#[test]
fn the_terminals_keys_are_listed_after_the_paths() {
    let scratch = Scratch::new("terminal_escape");
    let listed = scratch.run(&["config"]);
    assert_eq!(listed.code, 0, "{}", listed.stderr);
    let names: Vec<&str> = listed
        .stdout
        .lines()
        .filter_map(|line| line.split(" = ").next())
        .collect();
    let at = names
        .iter()
        .position(|name| *name == "paths.temp")
        .expect("paths.temp");
    assert_eq!(names[at + 1], "terminal.escape");
    assert!(!names.contains(&"setup.escape"));
    assert!(
        listed
            .stdout
            .lines()
            .any(|line| line == "terminal.escape = \"50ms\" (default)")
    );

    let variable = scratch.run_with(&["config"], &[("BILBO_TERMINAL_ESCAPE", "500ms")]);
    assert_eq!(variable.code, 0, "{}", variable.stderr);
    assert!(
        variable
            .stdout
            .lines()
            .any(|line| line == "terminal.escape = \"500ms\" (BILBO_TERMINAL_ESCAPE)"),
        "{}",
        variable.stdout
    );
    let old_variable = scratch.run_with(
        &["config", "terminal.escape"],
        &[("BILBO_SETUP_ESCAPE", "2s")],
    );
    assert_eq!(old_variable.code, 0, "{}", old_variable.stderr);
    assert_eq!(old_variable.stdout, "50ms\n");

    let named = scratch.run(&["config", "setup.escape"]);
    assert_eq!(named.code, 2);
    assert!(
        named
            .stderr
            .starts_with("bilbo: unknown key 'setup.escape'; the keys are "),
        "{}",
        named.stderr
    );
    let set = scratch.run(&["config", "set", "setup.escape", "50ms"]);
    assert_eq!(set.code, 2, "{}", set.stderr);
    assert!(set.stderr.contains("unknown key"), "{}", set.stderr);
    let config = scratch.config("[setup]\nescape = \"50ms\"\n");
    let file = scratch.run(&["config"]);
    assert_eq!(file.code, 2);
    assert!(
        file.stderr.starts_with(&format!(
            "bilbo: {config}:2: unknown key setup.escape; the keys are "
        )),
        "{}",
        file.stderr
    );
}

#[test]
fn the_spinners_keys_are_the_terminals_and_the_setup_one_is_gone() {
    let scratch = Scratch::new("terminal_spin");
    let listed = scratch.run(&["config"]);
    assert_eq!(listed.code, 0, "{}", listed.stderr);
    let lines: Vec<&str> = listed.stdout.lines().collect();
    assert!(lines.contains(&"terminal.spin = \"100ms\" (default)"));
    assert!(lines.contains(&"terminal.spin_after = \"500ms\" (default)"));
    assert!(lines.iter().all(|line| !line.starts_with("setup.spin")));

    let lookup = scratch.run(&["config", "terminal.spin_after"]);
    assert_eq!((lookup.code, lookup.stdout.as_str()), (0, "500ms\n"));
    let variable = scratch.run_with(
        &["config", "terminal.spin"],
        &[("BILBO_TERMINAL_SPIN", "250ms")],
    );
    assert_eq!((variable.code, variable.stdout.as_str()), (0, "250ms\n"));
    let set = scratch.run(&["config", "set", "terminal.spin_after", "2s"]);
    assert_eq!(set.code, 0, "{}", set.stderr);
    let after = scratch.run(&["config", "terminal.spin_after"]);
    assert_eq!(after.stdout, "2s\n");

    let named = scratch.run(&["config", "setup.spin"]);
    assert_eq!(named.code, 2);
    assert!(
        named
            .stderr
            .starts_with("bilbo: unknown key 'setup.spin'; the keys are "),
        "{}",
        named.stderr
    );
    let refused = scratch.run(&["config", "set", "setup.spin", "100ms"]);
    assert_eq!(refused.code, 2, "{}", refused.stderr);
    assert!(refused.stderr.contains("unknown key"), "{}", refused.stderr);
    let old = scratch.run_with(&["config", "terminal.spin"], &[("BILBO_SETUP_SPIN", "9s")]);
    assert_eq!((old.code, old.stdout.as_str()), (0, "100ms\n"));
    let config = scratch.config("[setup]\nspin = \"100ms\"\n");
    let file = scratch.run(&["config"]);
    assert_eq!(file.code, 2);
    assert!(
        file.stderr.starts_with(&format!(
            "bilbo: {config}:2: unknown key setup.spin; the keys are "
        )),
        "{}",
        file.stderr
    );
}
