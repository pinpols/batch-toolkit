#[cfg(test)]
mod suite {
    use std::fs;
    use std::io;
    use std::path::Path;
    #[cfg(unix)]
    use std::process::Command;
    use std::time::Duration;
    #[cfg(unix)]
    use std::time::Instant;

    use serde_json::Value;
    use tempfile::tempdir;

    use crate::tool_registry::DataAccessLevel;
    #[cfg(unix)]
    use crate::tool_registry::mcp_analysis_tools;

    use super::super::backup::verify_config_unchanged_before_commit;
    use super::super::doctor::{MAX_DOCTOR_STDERR_BYTES, spawn_bounded_stderr_reader};
    use super::super::*;

    fn sample_request(host: McpHost, scope: McpConfigScope, allow_dir: &Path) -> McpSetupRequest {
        McpSetupRequest {
            host,
            scope,
            project_dir: None,
            allow_dirs: vec![allow_dir.to_string_lossy().into_owned()],
            data_level: DataAccessLevel::Masked,
            server_name: None,
        }
    }

    #[test]
    fn json_merge_preserves_unrelated_fields_and_siblings_and_creates_backup() {
        let home = tempdir().unwrap();
        let data_dir = tempdir().unwrap();
        let claude_cfg = home.path().join(".claude.json");
        let original = r#"{
  "numStartups": 42,
  "theme": "dark",
  "projects": {
    "/work/demo": { "hasTrustDialogAccepted": true }
  },
  "mcpServers": {
    "github": {
      "command": "npx",
      "args": ["-y", "@modelcontextprotocol/server-github"]
    }
  }
}
"#;
        fs::write(&claude_cfg, original).unwrap();

        let req = sample_request(McpHost::ClaudeCode, McpConfigScope::User, data_dir.path());
        let res = apply_mcp_setup(&req, Path::new("/usr/local/bin/ottok"), home.path()).unwrap();
        assert!(res.applied);
        assert!(!res.removed);

        let backup = res.backup_path.expect("已有文件写入前应生成 .bak 备份");
        assert!(backup.ends_with(".bak"));
        assert_eq!(fs::read_to_string(&backup).unwrap(), original);

        let updated: Value =
            serde_json::from_str(&fs::read_to_string(&claude_cfg).unwrap()).unwrap();
        assert_eq!(updated["numStartups"], 42);
        assert_eq!(updated["theme"], "dark");
        assert_eq!(
            updated["projects"]["/work/demo"]["hasTrustDialogAccepted"],
            true
        );
        assert_eq!(updated["mcpServers"]["github"]["command"], "npx");
        assert_eq!(
            updated["mcpServers"]["ottok"]["command"],
            "/usr/local/bin/ottok"
        );
        let args = updated["mcpServers"]["ottok"]["args"].as_array().unwrap();
        assert_eq!(args[0], "mcp");
        assert_eq!(args[1], "--allow-dir");
        assert!(
            args.iter()
                .all(|v| v.as_str() != Some("--unrestricted-paths"))
        );

        let status = inspect_mcp_host_status(
            McpHost::ClaudeCode,
            McpConfigScope::User,
            home.path(),
            None,
            None,
        );
        assert!(status.config_exists);
        assert!(status.configured);
        assert_eq!(
            status.configured_command.as_deref(),
            Some("/usr/local/bin/ottok")
        );
        assert!(status.parse_error.is_none());
    }

    #[test]
    fn json_merge_and_uninstall_preserve_arbitrary_precision_numbers_verbatim() {
        let home = tempdir().unwrap();
        let data_dir = tempdir().unwrap();
        let claude_cfg = home.path().join(".claude.json");
        let big_num = "123456789012345678901234567890";
        let original = format!(
            concat!(
                "{{\n",
                "  \"large\": {big},\n",
                "  \"nested\": {{ \"precise\": 9007199254740993123456789 }},\n",
                "  \"mcpServers\": {{\n",
                "    \"other\": {{\n",
                "      \"command\": \"npx\",\n",
                "      \"args\": []\n",
                "    }}\n",
                "  }}\n",
                "}}\n"
            ),
            big = big_num
        );
        fs::write(&claude_cfg, &original).unwrap();

        let req = sample_request(McpHost::ClaudeCode, McpConfigScope::User, data_dir.path());
        apply_mcp_setup(&req, Path::new("/usr/local/bin/ottok"), home.path()).unwrap();

        let after_apply = fs::read_to_string(&claude_cfg).unwrap();
        assert!(
            after_apply.contains(&format!("\"large\": {big_num}")),
            "apply 后大整数精度丢失：\n{after_apply}"
        );
        assert!(
            after_apply.contains("\"precise\": 9007199254740993123456789"),
            "嵌套大整数精度丢失：\n{after_apply}"
        );
        assert!(!after_apply.contains("e+29"));

        // 再次覆盖更新 ottok（走替换路径）
        apply_mcp_setup(&req, Path::new("/opt/bin/ottok"), home.path()).unwrap();
        let after_update = fs::read_to_string(&claude_cfg).unwrap();
        assert!(after_update.contains(&format!("\"large\": {big_num}")));
        assert!(after_update.contains("/opt/bin/ottok"));

        // 卸载 ottok（走移除路径）
        let rm = uninstall_mcp_setup(
            McpHost::ClaudeCode,
            McpConfigScope::User,
            None,
            None,
            home.path(),
        )
        .unwrap();
        assert!(rm.removed);
        let after_uninstall = fs::read_to_string(&claude_cfg).unwrap();
        assert!(
            after_uninstall.contains(&format!("\"large\": {big_num}")),
            "uninstall 后大整数精度丢失：\n{after_uninstall}"
        );
        assert!(!after_uninstall.contains("\"ottok\""));
        assert!(after_uninstall.contains("\"other\""));
    }

    #[test]
    fn json_merge_fails_closed_on_invalid_json_or_non_object_mcp_servers() {
        let home = tempdir().unwrap();
        let data_dir = tempdir().unwrap();
        let ag_dir = home.path().join(".gemini").join("config");
        fs::create_dir_all(&ag_dir).unwrap();
        let ag_cfg = ag_dir.join("mcp_config.json");

        // 1) 非法 JSON（含注释或截断）
        let broken = "{ \"mcpServers\": { // broken json";
        fs::write(&ag_cfg, broken).unwrap();
        let req = sample_request(McpHost::Antigravity, McpConfigScope::User, data_dir.path());
        let err =
            apply_mcp_setup(&req, Path::new("/usr/local/bin/ottok"), home.path()).unwrap_err();
        assert!(err.to_string().contains("拒绝写入"));
        assert_eq!(fs::read_to_string(&ag_cfg).unwrap(), broken);

        // 2) mcpServers 不是 JSON 对象
        let wrong_shape = "{\"mcpServers\": [\"not-an-object\"]}";
        fs::write(&ag_cfg, wrong_shape).unwrap();
        let err2 =
            apply_mcp_setup(&req, Path::new("/usr/local/bin/ottok"), home.path()).unwrap_err();
        assert!(err2.to_string().contains("mcpServers"));
        assert_eq!(fs::read_to_string(&ag_cfg).unwrap(), wrong_shape);
    }

    #[cfg(unix)]
    #[test]
    fn unix_config_and_backup_permissions_enforce_strict_0600() {
        use std::os::unix::fs::PermissionsExt;

        let home = tempdir().unwrap();
        let data_dir = tempdir().unwrap();

        // 1) 新建配置文件应默认为 0600
        let ag_req = sample_request(McpHost::Antigravity, McpConfigScope::User, data_dir.path());
        let ag_res =
            apply_mcp_setup(&ag_req, Path::new("/usr/local/bin/ottok"), home.path()).unwrap();
        assert!(ag_res.backup_path.is_none());
        let ag_mode = fs::metadata(&ag_res.config_path)
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(
            ag_mode, 0o600,
            "新建配置权限应为 0600，实际为 {:o}",
            ag_mode
        );

        // 2) 原 0600 .claude.json 写入后保持 0600，且 .bak 也为 0600
        let claude_cfg = home.path().join(".claude.json");
        fs::write(&claude_cfg, "{\"theme\":\"dark\"}\n").unwrap();
        fs::set_permissions(&claude_cfg, fs::Permissions::from_mode(0o600)).unwrap();

        let claude_req = sample_request(McpHost::ClaudeCode, McpConfigScope::User, data_dir.path());
        let claude_res =
            apply_mcp_setup(&claude_req, Path::new("/usr/local/bin/ottok"), home.path()).unwrap();
        let updated_mode = fs::metadata(&claude_cfg).unwrap().permissions().mode() & 0o777;
        assert_eq!(updated_mode, 0o600);
        let bak_path = claude_res.backup_path.expect("应创建 .bak 备份");
        let bak_mode = fs::metadata(&bak_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(
            bak_mode, 0o600,
            ".bak 备份权限应为 0600，实际为 {:o}",
            bak_mode
        );

        // 3) 原 0644 配置文件写入后收紧至 0600（屏蔽 group/other 位，绝不放宽）
        let codex_dir = home.path().join(".codex");
        fs::create_dir_all(&codex_dir).unwrap();
        let codex_cfg = codex_dir.join("config.toml");
        fs::write(&codex_cfg, "model = \"o3\"\n").unwrap();
        fs::set_permissions(&codex_cfg, fs::Permissions::from_mode(0o644)).unwrap();

        let codex_req = sample_request(McpHost::Codex, McpConfigScope::User, data_dir.path());
        let codex_res =
            apply_mcp_setup(&codex_req, Path::new("/usr/local/bin/ottok"), home.path()).unwrap();
        let codex_mode = fs::metadata(&codex_cfg).unwrap().permissions().mode() & 0o777;
        assert_eq!(codex_mode, 0o600);
        let codex_bak_mode = fs::metadata(codex_res.backup_path.unwrap())
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(codex_bak_mode, 0o600);
    }

    #[cfg(unix)]
    #[test]
    fn project_scope_rejects_symlink_components_escaping_project_dir() {
        use std::os::unix::fs::symlink;

        let home = tempdir().unwrap();
        let project = tempdir().unwrap();
        let outside = tempdir().unwrap();
        let data_dir = tempdir().unwrap();

        // <project>/.codex -> <outside> 符号链接指向项目外目录
        symlink(outside.path(), project.path().join(".codex")).unwrap();

        let mut req = sample_request(McpHost::Codex, McpConfigScope::Project, data_dir.path());
        req.project_dir = Some(project.path().to_string_lossy().into_owned());

        let preview_err =
            preview_mcp_setup(&req, Path::new("/usr/local/bin/ottok"), home.path()).unwrap_err();
        assert!(
            preview_err.to_string().contains("符号链接"),
            "preview 实际错误：{preview_err}"
        );

        let apply_err =
            apply_mcp_setup(&req, Path::new("/usr/local/bin/ottok"), home.path()).unwrap_err();
        assert!(
            apply_err.to_string().contains("符号链接"),
            "apply 实际错误：{apply_err}"
        );

        let uninstall_err = uninstall_mcp_setup(
            McpHost::Codex,
            McpConfigScope::Project,
            Some(project.path()),
            None,
            home.path(),
        )
        .unwrap_err();
        assert!(
            uninstall_err.to_string().contains("符号链接"),
            "uninstall 实际错误：{uninstall_err}"
        );

        let status = inspect_mcp_host_status(
            McpHost::Codex,
            McpConfigScope::Project,
            home.path(),
            Some(project.path()),
            None,
        );
        assert!(!status.configured);
        assert!(
            status
                .parse_error
                .as_deref()
                .is_some_and(|e| e.contains("符号链接"))
        );

        // 确认外部目录零写入
        assert!(!outside.path().join("config.toml").exists());
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn preserves_trailing_space_directory_paths_without_trimming() {
        let home = tempdir().unwrap();
        let parent = tempdir().unwrap();
        let plain_dir = parent.path().join("data");
        let spaced_dir = parent.path().join("data ");
        fs::create_dir_all(&plain_dir).unwrap();
        fs::create_dir_all(&spaced_dir).unwrap();

        let canonical_plain = fs::canonicalize(&plain_dir).unwrap();
        let canonical_spaced = fs::canonicalize(&spaced_dir).unwrap();
        assert_ne!(canonical_plain, canonical_spaced);

        let req = McpSetupRequest {
            host: McpHost::ClaudeCode,
            scope: McpConfigScope::User,
            project_dir: None,
            allow_dirs: vec![spaced_dir.to_string_lossy().into_owned()],
            data_level: DataAccessLevel::Masked,
            server_name: None,
        };

        let preview =
            preview_mcp_setup(&req, Path::new("/usr/local/bin/ottok"), home.path()).unwrap();
        let expected_spaced = canonical_spaced.to_string_lossy().into_owned();
        let unexpected_plain = canonical_plain.to_string_lossy().into_owned();
        assert!(
            preview.args.contains(&expected_spaced),
            "应精确授权带尾空格目录 {expected_spaced:?}，实际 args: {:?}",
            preview.args
        );
        assert!(!preview.args.contains(&unexpected_plain));

        apply_mcp_setup(&req, Path::new("/usr/local/bin/ottok"), home.path()).unwrap();
        let status = inspect_mcp_host_status(
            McpHost::ClaudeCode,
            McpConfigScope::User,
            home.path(),
            None,
            None,
        );
        assert!(status.configured);
        assert!(status.configured_args.contains(&expected_spaced));
        assert!(!status.configured_args.contains(&unexpected_plain));
    }

    #[test]
    fn toml_merge_preserves_comments_and_siblings_and_escapes_windows_paths() {
        let home = tempdir().unwrap();
        let data_dir = tempdir().unwrap();
        let codex_dir = home.path().join(".codex");
        fs::create_dir_all(&codex_dir).unwrap();
        let codex_cfg = codex_dir.join("config.toml");

        let original = concat!(
            "# 全局 Codex 配置\n",
            "model = \"o3\"\n",
            "note = \"string with [mcp_servers.ottok] inside quotes\"\n",
            "\n",
            "[mcp_servers.ottok]\n",
            "command = \"/old/ottok\"\n",
            "args = [\"mcp\"]\n",
            "\n",
            "[mcp_servers.ottok.env]\n",
            "OLD_FLAG = \"1\"\n",
            "\n",
            "# 兄弟服务注释必须保留\n",
            "[mcp_servers.docs]\n",
            "command = \"npx\"\n",
            "args = [\"-y\", \"docs-mcp\"]\n",
        );
        fs::write(&codex_cfg, original).unwrap();

        let req = sample_request(McpHost::Codex, McpConfigScope::User, data_dir.path());
        let win_bin = Path::new(r#"C:\Program Files\OttoK\ottok.exe"#);
        let res = apply_mcp_setup(&req, win_bin, home.path()).unwrap();
        assert!(res.applied);
        assert!(res.backup_path.is_some());

        let updated = fs::read_to_string(&codex_cfg).unwrap();
        assert!(updated.contains("# 全局 Codex 配置"));
        assert!(updated.contains("note = \"string with [mcp_servers.ottok] inside quotes\""));
        assert!(updated.contains("# 兄弟服务注释必须保留"));
        assert!(updated.contains("[mcp_servers.docs]"));
        assert!(!updated.contains("[mcp_servers.ottok.env]"));
        assert!(!updated.contains("OLD_FLAG"));
        assert!(updated.contains(r#"command = "C:\\Program Files\\OttoK\\ottok.exe""#));

        let status = inspect_mcp_host_status(
            McpHost::Codex,
            McpConfigScope::User,
            home.path(),
            None,
            None,
        );
        assert!(status.configured);
        assert_eq!(
            status.configured_command.as_deref(),
            Some(r#"C:\Program Files\OttoK\ottok.exe"#)
        );
        assert!(status.parse_error.is_none());
    }

    #[test]
    fn toml_fails_closed_on_inline_table() {
        let home = tempdir().unwrap();
        let data_dir = tempdir().unwrap();
        let codex_dir = home.path().join(".codex");
        fs::create_dir_all(&codex_dir).unwrap();
        let codex_cfg = codex_dir.join("config.toml");

        let inline_cfg = "[mcp_servers]\nottok = { command = \"ottok\", args = [\"mcp\"] }\n";
        fs::write(&codex_cfg, inline_cfg).unwrap();

        let req = sample_request(McpHost::Codex, McpConfigScope::User, data_dir.path());
        let err =
            apply_mcp_setup(&req, Path::new("/usr/local/bin/ottok"), home.path()).unwrap_err();
        assert!(err.to_string().contains("内联表"));
        assert_eq!(fs::read_to_string(&codex_cfg).unwrap(), inline_cfg);
    }

    #[test]
    fn uninstall_is_idempotent_for_json_and_toml_and_preserves_siblings() {
        let home = tempdir().unwrap();
        let data_dir = tempdir().unwrap();

        // JSON 场景（Antigravity）
        let ag_dir = home.path().join(".gemini").join("config");
        fs::create_dir_all(&ag_dir).unwrap();
        let ag_cfg = ag_dir.join("mcp_config.json");
        fs::write(
            &ag_cfg,
            "{\"mcpServers\":{\"other\":{\"command\":\"other\",\"args\":[]}}}\n",
        )
        .unwrap();

        let req_ag = sample_request(McpHost::Antigravity, McpConfigScope::User, data_dir.path());
        apply_mcp_setup(&req_ag, Path::new("/usr/local/bin/ottok"), home.path()).unwrap();

        let rm1 = uninstall_mcp_setup(
            McpHost::Antigravity,
            McpConfigScope::User,
            None,
            None,
            home.path(),
        )
        .unwrap();
        assert!(rm1.removed);
        assert!(rm1.backup_path.is_some());
        let after_ag: Value = serde_json::from_str(&fs::read_to_string(&ag_cfg).unwrap()).unwrap();
        assert!(after_ag["mcpServers"].get("ottok").is_none());
        assert_eq!(after_ag["mcpServers"]["other"]["command"], "other");

        let rm2 = uninstall_mcp_setup(
            McpHost::Antigravity,
            McpConfigScope::User,
            None,
            None,
            home.path(),
        )
        .unwrap();
        assert!(!rm2.removed);
        assert!(rm2.backup_path.is_none());

        // TOML 场景（Codex）
        let codex_dir = home.path().join(".codex");
        fs::create_dir_all(&codex_dir).unwrap();
        let codex_cfg = codex_dir.join("config.toml");
        fs::write(
            &codex_cfg,
            "# keep me\n[mcp_servers.other]\ncommand = \"other\"\nargs = []\n",
        )
        .unwrap();
        let req_codex = sample_request(McpHost::Codex, McpConfigScope::User, data_dir.path());
        apply_mcp_setup(&req_codex, Path::new("/usr/local/bin/ottok"), home.path()).unwrap();

        let rm_toml1 = uninstall_mcp_setup(
            McpHost::Codex,
            McpConfigScope::User,
            None,
            None,
            home.path(),
        )
        .unwrap();
        assert!(rm_toml1.removed);
        let after_codex = fs::read_to_string(&codex_cfg).unwrap();
        assert!(after_codex.contains("# keep me"));
        assert!(after_codex.contains("[mcp_servers.other]"));
        assert!(!after_codex.contains("[mcp_servers.ottok]"));

        let rm_toml2 = uninstall_mcp_setup(
            McpHost::Codex,
            McpConfigScope::User,
            None,
            None,
            home.path(),
        )
        .unwrap();
        assert!(!rm_toml2.removed);
    }

    #[test]
    fn rejects_antigravity_project_scope_empty_allow_dirs_and_invalid_server_names() {
        let home = tempdir().unwrap();
        let data_dir = tempdir().unwrap();

        let mut req = sample_request(
            McpHost::Antigravity,
            McpConfigScope::Project,
            data_dir.path(),
        );
        req.project_dir = Some(data_dir.path().to_string_lossy().into_owned());
        let err =
            preview_mcp_setup(&req, Path::new("/usr/local/bin/ottok"), home.path()).unwrap_err();
        assert!(err.to_string().contains("user"));

        let empty_req = McpSetupRequest {
            host: McpHost::ClaudeCode,
            scope: McpConfigScope::User,
            project_dir: None,
            allow_dirs: Vec::new(),
            data_level: DataAccessLevel::Masked,
            server_name: None,
        };
        assert!(
            preview_mcp_setup(&empty_req, Path::new("/usr/local/bin/ottok"), home.path()).is_err()
        );

        for bad in ["", "bad name", "a.b", "ottok]", "a/b", &"a".repeat(65)] {
            assert!(validate_server_name(Some(bad)).is_err(), "应拒绝 {bad}");
        }
        assert_eq!(validate_server_name(None).unwrap(), "ottok");
        assert_eq!(
            validate_server_name(Some("ottok_prod-1")).unwrap(),
            "ottok_prod-1"
        );

        let raw_req = McpSetupRequest {
            host: McpHost::GenericJson,
            scope: McpConfigScope::User,
            project_dir: None,
            allow_dirs: vec![data_dir.path().to_string_lossy().into_owned()],
            data_level: DataAccessLevel::Raw,
            server_name: None,
        };
        let preview = preview_mcp_setup(&raw_req, Path::new("ottok"), home.path()).unwrap();
        assert!(preview.warnings.iter().any(|w| w.contains("RAW")));
        assert!(!preview.supports_auto_apply);
        assert!(preview.config_path.is_empty());
        assert!(!preview.already_configured);
        assert!(preview.cli_command.is_none());
        let parsed_snippet: Value = serde_json::from_str(&preview.snippet).unwrap();
        assert_eq!(parsed_snippet["mcpServers"]["ottok"]["command"], "ottok");
    }

    #[test]
    fn generic_json_supports_preview_only_and_blocks_apply_uninstall_and_project_scope() {
        let home = tempdir().unwrap();
        let data_dir = tempdir().unwrap();

        let mut proj_req = sample_request(
            McpHost::GenericJson,
            McpConfigScope::Project,
            data_dir.path(),
        );
        proj_req.project_dir = Some(data_dir.path().to_string_lossy().into_owned());
        let err_proj = preview_mcp_setup(&proj_req, Path::new("ottok"), home.path()).unwrap_err();
        assert!(err_proj.to_string().contains("user"));

        let user_req = sample_request(McpHost::GenericJson, McpConfigScope::User, data_dir.path());
        let err_apply = apply_mcp_setup(&user_req, Path::new("ottok"), home.path()).unwrap_err();
        assert!(err_apply.to_string().contains("复制"));

        let err_uninstall = uninstall_mcp_setup(
            McpHost::GenericJson,
            McpConfigScope::User,
            None,
            None,
            home.path(),
        )
        .unwrap_err();
        assert!(err_uninstall.to_string().contains("卸载"));

        let statuses = inspect_mcp_host_statuses(home.path(), None, None);
        assert_eq!(statuses.len(), 4);
        assert_eq!(
            statuses.iter().map(|s| s.host).collect::<Vec<_>>(),
            vec![
                McpHost::ClaudeCode,
                McpHost::Codex,
                McpHost::Antigravity,
                McpHost::GenericJson,
            ]
        );
        let generic = &statuses[3];
        assert_eq!(generic.display_name, "通用 MCP (JSON)");
        assert!(!generic.supports_project_scope);
        assert!(!generic.supports_auto_apply);
        assert!(generic.config_path.is_empty());
        assert!(!generic.config_exists);
        assert!(!generic.configured);
        assert!(generic.parse_error.is_none());

        let serialized = serde_json::to_value(generic).unwrap();
        assert_eq!(serialized["host"], "generic-json");
        assert_eq!(serialized["format"], "json");
        assert_eq!(serialized["supportsProjectScope"], false);
        assert_eq!(serialized["supportsAutoApply"], false);
    }

    #[test]
    fn toml_multiline_args_and_project_scope_paths_work() {
        let home = tempdir().unwrap();
        let proj = tempdir().unwrap();
        let data_dir = tempdir().unwrap();

        let codex_proj_dir = proj.path().join(".codex");
        fs::create_dir_all(&codex_proj_dir).unwrap();
        fs::write(
            codex_proj_dir.join("config.toml"),
            concat!(
                "[mcp_servers.ottok]\n",
                "command = \"/usr/local/bin/ottok\"\n",
                "args = [\n",
                "  \"mcp\", # subcommand\n",
                "  \"--allow-dir\",\n",
                "  \"/tmp/data\",\n",
                "  \"--data-level\",\n",
                "  \"masked\",\n",
                "]\n",
            ),
        )
        .unwrap();

        let status = inspect_mcp_host_status(
            McpHost::Codex,
            McpConfigScope::Project,
            home.path(),
            Some(proj.path()),
            None,
        );
        assert!(status.configured);
        assert!(status.parse_error.is_none());
        assert_eq!(
            status.configured_args,
            vec!["mcp", "--allow-dir", "/tmp/data", "--data-level", "masked"]
        );

        let mut claude_proj_req = sample_request(
            McpHost::ClaudeCode,
            McpConfigScope::Project,
            data_dir.path(),
        );
        claude_proj_req.project_dir = Some(proj.path().to_string_lossy().into_owned());
        let res = apply_mcp_setup(&claude_proj_req, Path::new("ottok"), home.path()).unwrap();
        assert!(res.applied);
        assert!(proj.path().join(".mcp.json").is_file());
    }

    #[test]
    fn rejects_directory_or_special_file_as_target_or_allow_dir() {
        let home = tempdir().unwrap();
        let data_dir = tempdir().unwrap();

        let claude_as_dir = home.path().join(".claude.json");
        fs::create_dir_all(&claude_as_dir).unwrap();
        let req = sample_request(McpHost::ClaudeCode, McpConfigScope::User, data_dir.path());
        assert!(apply_mcp_setup(&req, Path::new("ottok"), home.path()).is_err());

        let regular_file = data_dir.path().join("sample.csv");
        fs::write(&regular_file, "a,b\n1,2\n").unwrap();
        let bad_dir_req = McpSetupRequest {
            host: McpHost::Antigravity,
            scope: McpConfigScope::User,
            project_dir: None,
            allow_dirs: vec![regular_file.to_string_lossy().into_owned()],
            data_level: DataAccessLevel::Masked,
            server_name: None,
        };
        assert!(preview_mcp_setup(&bad_dir_req, Path::new("ottok"), home.path()).is_err());

        #[cfg(unix)]
        {
            let ag_dir = home.path().join(".gemini").join("config");
            fs::create_dir_all(&ag_dir).unwrap();
            let fifo_cfg = ag_dir.join("mcp_config.json");
            let status = Command::new("mkfifo").arg(&fifo_cfg).status().unwrap();
            assert!(status.success());

            let fifo_req =
                sample_request(McpHost::Antigravity, McpConfigScope::User, data_dir.path());
            let err = apply_mcp_setup(&fifo_req, Path::new("ottok"), home.path()).unwrap_err();
            assert!(
                err.to_string().contains("特殊文件") || err.to_string().contains("非普通文件"),
                "实际错误：{err}"
            );
        }
    }

    #[test]
    fn doctor_reports_missing_binary_and_all_four_host_statuses() {
        let home = tempdir().unwrap();
        let data_dir = tempdir().unwrap();
        let missing_bin = home.path().join("nonexistent-ottok");

        let report = run_mcp_doctor(
            &missing_bin,
            &[data_dir.path().to_string_lossy().into_owned()],
            DataAccessLevel::Masked,
            home.path(),
            None,
            1_000,
        );
        assert!(!report.ok);
        assert_eq!(report.expected_tool_count, 10);
        assert_eq!(report.host_statuses.len(), 4);
        assert!(!report.checks[0].ok);
    }

    #[cfg(unix)]
    #[test]
    fn doctor_performs_real_stdio_handshake_and_enforces_timeout() {
        use std::os::unix::fs::PermissionsExt;

        let home = tempdir().unwrap();
        let data_dir = tempdir().unwrap();

        let tool_items: Vec<String> = mcp_analysis_tools()
            .iter()
            .map(|t| format!(r#"{{"name":"{}"}}"#, t.name))
            .collect();
        let tools_json = format!("[{}]", tool_items.join(","));

        let ok_script = home.path().join("fake-ottok-ok.sh");
        let script_body = format!(
            "#!/bin/sh\nwhile IFS= read -r line; do\n  case \"$line\" in\n    *\"initialize\"*)\n      echo '{{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{{\"protocolVersion\":\"2024-11-05\"}}}}'\n      ;;\n    *\"tools/list\"*)\n      echo '{{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{{\"tools\":{tools_json}}}}}'\n      ;;\n  esac\ndone\n"
        );
        fs::write(&ok_script, script_body).unwrap();
        let mut perms = fs::metadata(&ok_script).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&ok_script, perms).unwrap();

        let report = run_mcp_doctor(
            &ok_script,
            &[data_dir.path().to_string_lossy().into_owned()],
            DataAccessLevel::Masked,
            home.path(),
            None,
            3_000,
        );
        assert!(report.ok, "checks: {:?}", report.checks);
        assert_eq!(report.protocol_version.as_deref(), Some("2024-11-05"));
        assert_eq!(report.tool_count, 10);
        assert_eq!(report.expected_tool_count, 10);

        let hang_script = home.path().join("fake-ottok-hang.sh");
        fs::write(&hang_script, "#!/bin/sh\nsleep 30\n").unwrap();
        let mut perms2 = fs::metadata(&hang_script).unwrap().permissions();
        perms2.set_mode(0o755);
        fs::set_permissions(&hang_script, perms2).unwrap();

        let started = Instant::now();
        let timeout_report = run_mcp_doctor(
            &hang_script,
            &[data_dir.path().to_string_lossy().into_owned()],
            DataAccessLevel::Masked,
            home.path(),
            None,
            250,
        );
        assert!(!timeout_report.ok);
        assert!(started.elapsed() < Duration::from_secs(3));
        assert!(
            timeout_report
                .checks
                .iter()
                .any(|c| c.id == "mcp-initialize" && !c.ok && c.detail.contains("超时"))
        );
    }

    #[test]
    fn toml_fails_closed_on_any_top_level_inline_mcp_servers_table() {
        let home = tempdir().unwrap();
        let data_dir = tempdir().unwrap();
        let codex_dir = home.path().join(".codex");
        fs::create_dir_all(&codex_dir).unwrap();
        let codex_cfg = codex_dir.join("config.toml");

        let inline_other =
            "mcp_servers = { other = { command = \"npx\", args = [\"-y\", \"foo\"] } }\n";
        fs::write(&codex_cfg, inline_other).unwrap();

        let req = sample_request(McpHost::Codex, McpConfigScope::User, data_dir.path());
        let err =
            apply_mcp_setup(&req, Path::new("/usr/local/bin/ottok"), home.path()).unwrap_err();
        assert!(err.to_string().contains("内联表"), "实际错误：{err}");
        assert_eq!(fs::read_to_string(&codex_cfg).unwrap(), inline_other);

        let status = inspect_mcp_host_status(
            McpHost::Codex,
            McpConfigScope::User,
            home.path(),
            None,
            None,
        );
        assert!(!status.configured);
        assert!(
            status
                .parse_error
                .as_deref()
                .is_some_and(|e| e.contains("内联表"))
        );
    }

    #[test]
    fn utf8_bom_configs_parse_and_merge_cleanly_while_backup_preserves_bom() {
        let home = tempdir().unwrap();
        let data_dir = tempdir().unwrap();

        let claude_cfg = home.path().join(".claude.json");
        let bom_json_bytes =
        b"\xEF\xBB\xBF{\"theme\":\"dark\",\"mcpServers\":{\"other\":{\"command\":\"npx\",\"args\":[]}}}\n";
        fs::write(&claude_cfg, bom_json_bytes).unwrap();

        let req_json = sample_request(McpHost::ClaudeCode, McpConfigScope::User, data_dir.path());
        let res_json =
            apply_mcp_setup(&req_json, Path::new("/usr/local/bin/ottok"), home.path()).unwrap();
        assert!(res_json.applied);
        let bak_json = res_json.backup_path.expect("应保留原 BOM 字节备份");
        assert_eq!(fs::read(&bak_json).unwrap(), bom_json_bytes);
        let parsed_json: Value =
            serde_json::from_str(&fs::read_to_string(&claude_cfg).unwrap()).unwrap();
        assert_eq!(parsed_json["theme"], "dark");
        assert_eq!(parsed_json["mcpServers"]["other"]["command"], "npx");
        assert_eq!(
            parsed_json["mcpServers"]["ottok"]["command"],
            "/usr/local/bin/ottok"
        );

        let codex_dir = home.path().join(".codex");
        fs::create_dir_all(&codex_dir).unwrap();
        let codex_cfg = codex_dir.join("config.toml");
        let bom_toml_bytes =
            b"\xEF\xBB\xBF[mcp_servers.ottok]\ncommand = \"/old/ottok\"\nargs = [\"mcp\"]\n";
        fs::write(&codex_cfg, bom_toml_bytes).unwrap();

        let req_toml = sample_request(McpHost::Codex, McpConfigScope::User, data_dir.path());
        let res_toml =
            apply_mcp_setup(&req_toml, Path::new("/usr/local/bin/ottok"), home.path()).unwrap();
        assert!(res_toml.applied);
        let bak_toml = res_toml.backup_path.expect("应保留原 BOM 字节备份");
        assert_eq!(fs::read(&bak_toml).unwrap(), bom_toml_bytes);

        let updated_toml = fs::read_to_string(&codex_cfg).unwrap();
        assert_eq!(
            updated_toml.matches("[mcp_servers.ottok]").count(),
            1,
            "BOM 首行表头应被精准替换而非重复追加：\n{updated_toml}"
        );
        assert!(!updated_toml.contains("/old/ottok"));
    }

    #[test]
    fn toml_multiline_nested_arrays_with_leading_brackets_preserved_verbatim() {
        let home = tempdir().unwrap();
        let data_dir = tempdir().unwrap();
        let codex_dir = home.path().join(".codex");
        fs::create_dir_all(&codex_dir).unwrap();
        let codex_cfg = codex_dir.join("config.toml");

        let original = concat!(
            "matrix = [\n",
            "  [\"a\", \"b\"],\n",
            "  [\"c\"]\n",
            "]\n",
            "model = \"o3\"\n",
        );
        fs::write(&codex_cfg, original).unwrap();

        let req = sample_request(McpHost::Codex, McpConfigScope::User, data_dir.path());
        let res = apply_mcp_setup(&req, Path::new("/usr/local/bin/ottok"), home.path()).unwrap();
        assert!(res.applied);

        let updated = fs::read_to_string(&codex_cfg).unwrap();
        assert!(
            updated.contains("matrix = [\n  [\"a\", \"b\"],\n  [\"c\"]\n]\n"),
            "多行嵌套数组应原样保留，不得被误判为表头：\n{updated}"
        );
        assert!(updated.contains("[mcp_servers.ottok]"));

        let rm = uninstall_mcp_setup(
            McpHost::Codex,
            McpConfigScope::User,
            None,
            None,
            home.path(),
        )
        .unwrap();
        assert!(rm.removed);
        assert_eq!(fs::read_to_string(&codex_cfg).unwrap(), original);
    }

    #[test]
    fn inspect_toml_reports_parse_error_on_duplicate_target_table_header() {
        let home = tempdir().unwrap();
        let codex_dir = home.path().join(".codex");
        fs::create_dir_all(&codex_dir).unwrap();
        let codex_cfg = codex_dir.join("config.toml");

        fs::write(
            &codex_cfg,
            concat!(
                "[mcp_servers.ottok]\n",
                "command = \"/a/ottok\"\n",
                "args = [\"mcp\"]\n\n",
                "[mcp_servers.ottok]\n",
                "command = \"/b/ottok\"\n",
                "args = [\"mcp\"]\n",
            ),
        )
        .unwrap();
        let dup_status = inspect_mcp_host_status(
            McpHost::Codex,
            McpConfigScope::User,
            home.path(),
            None,
            None,
        );
        assert!(!dup_status.configured);
        assert!(
            dup_status
                .parse_error
                .as_deref()
                .is_some_and(|e| e.contains("重复")),
            "实际状态：{dup_status:?}"
        );

        fs::write(
            &codex_cfg,
            concat!(
                "[mcp_servers.ottok]\n",
                "command = \"/usr/local/bin/ottok\"\n",
                "args = [\"mcp\"]\n\n",
                "[mcp_servers.ottok.env]\n",
                "RUST_LOG = \"warn\"\n",
            ),
        )
        .unwrap();
        let valid_status = inspect_mcp_host_status(
            McpHost::Codex,
            McpConfigScope::User,
            home.path(),
            None,
            None,
        );
        assert!(valid_status.configured);
        assert!(valid_status.parse_error.is_none());
    }

    #[test]
    fn bounded_stderr_reader_drains_beyond_cap_without_blocking() {
        let noisy_bytes = vec![b'E'; MAX_DOCTOR_STDERR_BYTES * 8 + 137];
        let cursor = io::Cursor::new(noisy_bytes);
        let rx = spawn_bounded_stderr_reader(cursor);
        let captured = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(captured.len(), MAX_DOCTOR_STDERR_BYTES);
    }

    #[test]
    fn json_fails_closed_on_duplicate_mcp_servers_or_target_server_keys() {
        let home = tempdir().unwrap();
        let data_dir = tempdir().unwrap();
        let claude_cfg = home.path().join(".claude.json");
        let req = sample_request(McpHost::ClaudeCode, McpConfigScope::User, data_dir.path());

        // 1) mcpServers 下存在重复目标 server_name 键 -> inspect/apply/uninstall 全部 fail-closed
        let dup_server = r#"{"mcpServers":{"ottok":{"command":"stale1","args":[]},"ottok":{"command":"stale2","args":[]}}}"#;
        fs::write(&claude_cfg, dup_server).unwrap();

        let status1 = inspect_mcp_host_status(
            McpHost::ClaudeCode,
            McpConfigScope::User,
            home.path(),
            None,
            None,
        );
        assert!(!status1.configured);
        assert!(
            status1
                .parse_error
                .as_deref()
                .is_some_and(|e| e.contains("重复"))
        );

        let apply_err1 =
            apply_mcp_setup(&req, Path::new("/usr/local/bin/ottok"), home.path()).unwrap_err();
        assert!(apply_err1.to_string().contains("重复"));

        let uninstall_err1 = uninstall_mcp_setup(
            McpHost::ClaudeCode,
            McpConfigScope::User,
            None,
            None,
            home.path(),
        )
        .unwrap_err();
        assert!(uninstall_err1.to_string().contains("重复"));
        assert_eq!(fs::read_to_string(&claude_cfg).unwrap(), dup_server);

        // 2) 根节点存在重复 mcpServers 键 -> inspect/apply/uninstall 全部 fail-closed
        let dup_root = r#"{"mcpServers":{"other":{"command":"a","args":[]}},"mcpServers":{"ottok":{"command":"b","args":[]}}}"#;
        fs::write(&claude_cfg, dup_root).unwrap();

        let status2 = inspect_mcp_host_status(
            McpHost::ClaudeCode,
            McpConfigScope::User,
            home.path(),
            None,
            None,
        );
        assert!(!status2.configured);
        assert!(
            status2
                .parse_error
                .as_deref()
                .is_some_and(|e| e.contains("重复"))
        );

        let apply_err2 =
            apply_mcp_setup(&req, Path::new("/usr/local/bin/ottok"), home.path()).unwrap_err();
        assert!(apply_err2.to_string().contains("重复"));

        let uninstall_err2 = uninstall_mcp_setup(
            McpHost::ClaudeCode,
            McpConfigScope::User,
            None,
            None,
            home.path(),
        )
        .unwrap_err();
        assert!(uninstall_err2.to_string().contains("重复"));
        assert_eq!(fs::read_to_string(&claude_cfg).unwrap(), dup_root);
    }

    #[test]
    fn concurrent_setup_and_uninstall_preserve_all_entries_and_distinct_backups() {
        use std::sync::{Arc, Barrier};
        use std::thread;

        let home = tempdir().unwrap();
        let data_dir = tempdir().unwrap();
        let claude_cfg = home.path().join(".claude.json");
        fs::write(
            &claude_cfg,
            "{\"theme\":\"dark\",\"mcpServers\":{\"base\":{\"command\":\"npx\",\"args\":[]}}}\n",
        )
        .unwrap();

        // 1) Setup × Setup 并发写入 `one` 和 `two`
        let barrier = Arc::new(Barrier::new(2));
        let mut handles = Vec::new();
        for name in ["one", "two"] {
            let b = Arc::clone(&barrier);
            let h_path = home.path().to_path_buf();
            let d_path = data_dir.path().to_string_lossy().into_owned();
            handles.push(thread::spawn(move || {
                let req = McpSetupRequest {
                    host: McpHost::ClaudeCode,
                    scope: McpConfigScope::User,
                    project_dir: None,
                    allow_dirs: vec![d_path],
                    data_level: DataAccessLevel::Masked,
                    server_name: Some(name.to_string()),
                };
                b.wait();
                apply_mcp_setup(&req, Path::new("/usr/local/bin/ottok"), &h_path)
            }));
        }

        let mut backups = Vec::new();
        for h in handles {
            let res = h.join().unwrap().unwrap();
            assert!(res.applied);
            if let Some(bak) = res.backup_path {
                backups.push(bak);
            }
        }
        assert_eq!(backups.len(), 2);
        assert_ne!(backups[0], backups[1], "两次并发备份文件名绝不能互相覆盖");

        let merged: Value =
            serde_json::from_str(&fs::read_to_string(&claude_cfg).unwrap()).unwrap();
        assert_eq!(merged["theme"], "dark");
        assert!(merged["mcpServers"].get("base").is_some());
        assert!(merged["mcpServers"].get("one").is_some());
        assert!(merged["mcpServers"].get("two").is_some());

        // 2) Setup (`three`) × Uninstall (`one`) 并发执行，二者均不丢变更、不损坏文件
        let barrier2 = Arc::new(Barrier::new(2));
        let b_setup = Arc::clone(&barrier2);
        let h_setup = home.path().to_path_buf();
        let d_setup = data_dir.path().to_string_lossy().into_owned();
        let t_setup = thread::spawn(move || {
            let req = McpSetupRequest {
                host: McpHost::ClaudeCode,
                scope: McpConfigScope::User,
                project_dir: None,
                allow_dirs: vec![d_setup],
                data_level: DataAccessLevel::Masked,
                server_name: Some("three".to_string()),
            };
            b_setup.wait();
            apply_mcp_setup(&req, Path::new("/usr/local/bin/ottok"), &h_setup)
        });

        let b_uninst = Arc::clone(&barrier2);
        let h_uninst = home.path().to_path_buf();
        let t_uninst = thread::spawn(move || {
            b_uninst.wait();
            uninstall_mcp_setup(
                McpHost::ClaudeCode,
                McpConfigScope::User,
                None,
                Some("one"),
                &h_uninst,
            )
        });

        let setup_res = t_setup.join().unwrap().unwrap();
        let uninst_res = t_uninst.join().unwrap().unwrap();
        assert!(setup_res.applied);
        assert!(uninst_res.removed);
        assert_ne!(setup_res.backup_path, uninst_res.backup_path);

        let final_doc: Value =
            serde_json::from_str(&fs::read_to_string(&claude_cfg).unwrap()).unwrap();
        assert!(final_doc["mcpServers"].get("base").is_some());
        assert!(final_doc["mcpServers"].get("one").is_none());
        assert!(final_doc["mcpServers"].get("two").is_some());
        assert!(final_doc["mcpServers"].get("three").is_some());

        // 3) 提交前外部变更检测直接验证
        let snapshot = fs::read(&claude_cfg).unwrap();
        verify_config_unchanged_before_commit(&claude_cfg, Some(&snapshot)).unwrap();
        fs::write(&claude_cfg, "{\"external\":true}\n").unwrap();
        let conflict_err =
            verify_config_unchanged_before_commit(&claude_cfg, Some(&snapshot)).unwrap_err();
        assert!(conflict_err.to_string().contains("外部进程修改"));
    }

    #[test]
    fn duplicate_toml_and_non_object_json_entries_fail_closed_without_creating_backup() {
        let home = tempdir().unwrap();
        let data_dir = tempdir().unwrap();

        // 1) TOML 重复 [mcp_servers.ottok] 表头：apply 与 uninstall 均 fail-closed，零 .bak，原文件不变
        let codex_dir = home.path().join(".codex");
        fs::create_dir_all(&codex_dir).unwrap();
        let codex_cfg = codex_dir.join("config.toml");
        let dup_toml = concat!(
            "[mcp_servers.ottok]\n",
            "command = \"/a/ottok\"\n",
            "args = [\"mcp\"]\n\n",
            "[mcp_servers.ottok]\n",
            "command = \"/b/ottok\"\n",
            "args = [\"mcp\"]\n",
        );
        fs::write(&codex_cfg, dup_toml).unwrap();

        let toml_req = sample_request(McpHost::Codex, McpConfigScope::User, data_dir.path());
        assert!(
            apply_mcp_setup(&toml_req, Path::new("/usr/local/bin/ottok"), home.path()).is_err()
        );
        assert!(
            uninstall_mcp_setup(
                McpHost::Codex,
                McpConfigScope::User,
                None,
                None,
                home.path()
            )
            .is_err()
        );
        assert_eq!(fs::read_to_string(&codex_cfg).unwrap(), dup_toml);
        let toml_baks: Vec<_> = fs::read_dir(&codex_dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().ends_with(".bak"))
            .collect();
        assert!(toml_baks.is_empty(), "异常 TOML 拦截时绝不能创建 .bak 备份");

        // 2) JSON mcpServers.ottok 非对象（字符串/数组/数字/null/布尔）：apply 与 uninstall 均 fail-closed，零 .bak，原文件不变
        let claude_cfg = home.path().join(".claude.json");
        for bad_val in ["\"oops\"", "123", "[]", "null", "true"] {
            let bad_json = format!("{{\"mcpServers\":{{\"ottok\":{bad_val}}}}}\n");
            fs::write(&claude_cfg, &bad_json).unwrap();

            let json_req =
                sample_request(McpHost::ClaudeCode, McpConfigScope::User, data_dir.path());
            let err_apply =
                apply_mcp_setup(&json_req, Path::new("/usr/local/bin/ottok"), home.path())
                    .unwrap_err();
            assert!(
                err_apply.to_string().contains("不是 JSON 对象"),
                "bad_val={bad_val}, err={err_apply}"
            );
            let err_uninst = uninstall_mcp_setup(
                McpHost::ClaudeCode,
                McpConfigScope::User,
                None,
                None,
                home.path(),
            )
            .unwrap_err();
            assert!(
                err_uninst.to_string().contains("不是 JSON 对象"),
                "bad_val={bad_val}, err={err_uninst}"
            );
            assert_eq!(fs::read_to_string(&claude_cfg).unwrap(), bad_json);
        }
        let json_baks: Vec<_> = fs::read_dir(home.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().ends_with(".bak"))
            .collect();
        assert!(json_baks.is_empty(), "异常 JSON 拦截时绝不能创建 .bak 备份");
    }

    #[test]
    fn apply_mcp_setup_returns_raw_security_warning_and_uninstall_returns_empty_warnings() {
        let home = tempdir().unwrap();
        let data_dir = tempdir().unwrap();

        let raw_req = McpSetupRequest {
            host: McpHost::ClaudeCode,
            scope: McpConfigScope::User,
            project_dir: None,
            allow_dirs: vec![data_dir.path().to_string_lossy().into_owned()],
            data_level: DataAccessLevel::Raw,
            server_name: None,
        };
        let preview =
            preview_mcp_setup(&raw_req, Path::new("/usr/local/bin/ottok"), home.path()).unwrap();
        let applied =
            apply_mcp_setup(&raw_req, Path::new("/usr/local/bin/ottok"), home.path()).unwrap();
        assert!(applied.applied);
        assert!(
            applied.warnings.iter().any(|w| w.contains("RAW")),
            "RAW 模式 apply 应返回中文安全提示：{:?}",
            applied.warnings
        );
        assert_eq!(applied.warnings[0], preview.warnings[0]);

        let masked_req = sample_request(McpHost::ClaudeCode, McpConfigScope::User, data_dir.path());
        let applied_masked =
            apply_mcp_setup(&masked_req, Path::new("/usr/local/bin/ottok"), home.path()).unwrap();
        assert!(applied_masked.warnings.is_empty());

        let removed = uninstall_mcp_setup(
            McpHost::ClaudeCode,
            McpConfigScope::User,
            None,
            None,
            home.path(),
        )
        .unwrap();
        assert!(removed.removed);
        assert!(removed.warnings.is_empty());
    }

    #[test]
    fn malformed_command_and_args_types_fail_closed_across_preview_apply_and_uninstall() {
        let home = tempdir().unwrap();
        let data_dir = tempdir().unwrap();

        // 1) TOML: command = 123 / args = [123] / args = 123
        let codex_dir = home.path().join(".codex");
        fs::create_dir_all(&codex_dir).unwrap();
        let codex_cfg = codex_dir.join("config.toml");
        for bad_toml in [
            "[mcp_servers.ottok]\ncommand = 123\nargs = [\"mcp\"]\n",
            "[mcp_servers.ottok]\ncommand = \"ottok\"\nargs = [123]\n",
            "[mcp_servers.ottok]\ncommand = \"ottok\"\nargs = 123\n",
        ] {
            fs::write(&codex_cfg, bad_toml).unwrap();
            let req = sample_request(McpHost::Codex, McpConfigScope::User, data_dir.path());
            let preview =
                preview_mcp_setup(&req, Path::new("/usr/local/bin/ottok"), home.path()).unwrap();
            assert!(
                preview.warnings.iter().any(|w| w.contains("解析问题")),
                "preview 应提示异常：{:?}",
                preview.warnings
            );
            assert!(apply_mcp_setup(&req, Path::new("/usr/local/bin/ottok"), home.path()).is_err());
            assert!(
                uninstall_mcp_setup(
                    McpHost::Codex,
                    McpConfigScope::User,
                    None,
                    None,
                    home.path()
                )
                .is_err()
            );
            assert_eq!(fs::read_to_string(&codex_cfg).unwrap(), bad_toml);
        }
        let toml_baks: Vec<_> = fs::read_dir(&codex_dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().ends_with(".bak"))
            .collect();
        assert!(toml_baks.is_empty(), "TOML 异常类型不应产生 .bak");

        // 2) JSON: command: 123 / args: [123] / args: "oops"
        let claude_cfg = home.path().join(".claude.json");
        for bad_json in [
            "{\"mcpServers\":{\"ottok\":{\"command\":123,\"args\":[]}}}\n",
            "{\"mcpServers\":{\"ottok\":{\"command\":\"ottok\",\"args\":[123]}}}\n",
            "{\"mcpServers\":{\"ottok\":{\"command\":\"ottok\",\"args\":\"oops\"}}}\n",
        ] {
            fs::write(&claude_cfg, bad_json).unwrap();
            let req = sample_request(McpHost::ClaudeCode, McpConfigScope::User, data_dir.path());
            let preview =
                preview_mcp_setup(&req, Path::new("/usr/local/bin/ottok"), home.path()).unwrap();
            assert!(preview.warnings.iter().any(|w| w.contains("解析问题")));
            assert!(apply_mcp_setup(&req, Path::new("/usr/local/bin/ottok"), home.path()).is_err());
            assert!(
                uninstall_mcp_setup(
                    McpHost::ClaudeCode,
                    McpConfigScope::User,
                    None,
                    None,
                    home.path()
                )
                .is_err()
            );
            assert_eq!(fs::read_to_string(&claude_cfg).unwrap(), bad_json);
        }
        let json_baks: Vec<_> = fs::read_dir(home.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().ends_with(".bak"))
            .collect();
        assert!(json_baks.is_empty(), "JSON 异常类型不应产生 .bak");
    }

    #[test]
    fn orphan_toml_subtable_reports_configured_with_parse_error_and_fails_closed() {
        let home = tempdir().unwrap();
        let data_dir = tempdir().unwrap();
        let codex_dir = home.path().join(".codex");
        fs::create_dir_all(&codex_dir).unwrap();
        let codex_cfg = codex_dir.join("config.toml");

        let orphan = "[mcp_servers.ottok.env]\nRUST_LOG = \"debug\"\n";
        fs::write(&codex_cfg, orphan).unwrap();

        let status = inspect_mcp_host_status(
            McpHost::Codex,
            McpConfigScope::User,
            home.path(),
            None,
            None,
        );
        assert!(status.configured, "残留子表应标记 configured=true");
        assert!(
            status
                .parse_error
                .as_deref()
                .is_some_and(|e| e.contains("残留子表")),
            "实际 parse_error：{:?}",
            status.parse_error
        );

        let req = sample_request(McpHost::Codex, McpConfigScope::User, data_dir.path());
        let preview =
            preview_mcp_setup(&req, Path::new("/usr/local/bin/ottok"), home.path()).unwrap();
        assert!(preview.already_configured);
        assert!(preview.warnings.iter().any(|w| w.contains("残留子表")));

        let apply_err =
            apply_mcp_setup(&req, Path::new("/usr/local/bin/ottok"), home.path()).unwrap_err();
        assert!(apply_err.to_string().contains("残留子表"));

        let uninstall_err = uninstall_mcp_setup(
            McpHost::Codex,
            McpConfigScope::User,
            None,
            None,
            home.path(),
        )
        .unwrap_err();
        assert!(uninstall_err.to_string().contains("残留子表"));

        assert_eq!(fs::read_to_string(&codex_cfg).unwrap(), orphan);
        let baks: Vec<_> = fs::read_dir(&codex_dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().ends_with(".bak"))
            .collect();
        assert!(baks.is_empty());
    }
}
