use super::*;

fn agent(id: &str) -> Agent {
    let (command, args) = match id {
        "pi" => ("pi-acp", vec![]),
        "cline" => ("cline", vec!["--acp"]),
        "omp" => ("omp", vec!["acp"]),
        "hermes" => ("hermes", vec!["acp"]),
        "kimi" => ("kimi", vec!["acp"]),
        _ => unreachable!(),
    };
    serde_json::from_value(
        json!({"id":id,"name":id,"command":command,"args":args,"protocol":"acp"}),
    )
    .unwrap()
}

#[test]
fn only_unmodified_builtin_launches_can_reuse_a_desktop_runtime() {
    for id in [
        "pi",
        "omp",
        "hermes",
        "cline",
        "kimi",
    ] {
        let original = agent(id);
        assert!(default_agent(&original));
        let mut custom = original.clone();
        custom.command = "/custom/agent".into();
        assert!(!default_agent(&custom));
        let mut custom = original.clone();
        custom.args.push("--custom".into());
        assert!(!default_agent(&custom));
        let mut custom = original.clone();
        custom.protocol = "zcode".into();
        assert!(!default_agent(&custom));
        let mut custom = original.clone();
        custom.instance_id = Some(uuid::Uuid::new_v4().to_string());
        assert!(!default_agent(&custom));
        let mut custom = original;
        custom.env.insert("CUSTOM_HOME".into(), "/account".into());
        assert!(default_agent(&custom));
        assert!(guide(&custom).contains("安装管理"));
    }
}

#[tokio::test]
async fn standalone_cli_precedes_installed_desktop_and_custom_commands_never_fall_back() {
    let temp =
        crate::data_paths::scratch(&format!("desktop-cli-priority-{}", uuid::Uuid::new_v4()))
            .unwrap();
    let path = temp.path().to_str().unwrap();
    for id in ["pi", "omp", "hermes", "cline", "kimi"] {
        let mut a = agent(id);
        let file = temp.path().join(format!(
            "{}{}",
            a.command,
            if cfg!(windows) { ".cmd" } else { "" }
        ));
        std::fs::write(&file, "path resolution fixture").unwrap();
        let original_args = a.args.clone();
        crate::prepare_agent_launch(&mut a, path).await.unwrap();
        assert_eq!(
            dunce::canonicalize(a.command).unwrap(),
            dunce::canonicalize(file).unwrap()
        );
        assert_eq!(a.args, original_args);

        let mut a = agent(id);
        a.command = temp
            .path()
            .join("missing-custom-agent")
            .to_str()
            .unwrap()
            .into();
        assert!(crate::prepare_agent_launch(&mut a, path).await.is_err());
    }
}

#[test]
fn gui_only_installations_fail_and_later_complete_installations_can_be_used() {
    let temp =
        crate::data_paths::scratch(&format!("desktop-agents-{}", uuid::Uuid::new_v4())).unwrap();
    let candidates: Vec<_> = ["用户 安装", "system"]
        .map(|folder| Candidate {
            root: temp.path().join(folder),
            entry: "native-agent",
            marker: "desktop-app",
        })
        .into();
    let mut a = agent("cline");
    assert_eq!(locate_in(&a, &candidates).unwrap(), None);
    for c in &candidates {
        std::fs::create_dir_all(&c.root).unwrap();
        std::fs::write(c.root.join(c.marker), "GUI").unwrap();
    }
    assert!(locate_in(&a, &candidates).unwrap_err().contains("独立 CLI"));
    let runtime = candidates[1].root.join(candidates[1].entry);
    std::fs::write(&runtime, "test runtime").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert!(entry(&candidates[1]).is_none());
        std::fs::set_permissions(&runtime, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let found = locate_in(&a, &candidates).unwrap().unwrap();
    assert_eq!(
        dunce::canonicalize(found).unwrap(),
        dunce::canonicalize(runtime).unwrap()
    );
    a.command = "/configured/cline".into();
    assert_eq!(locate_in(&a, &candidates).unwrap(), None);
}

#[cfg(unix)]
#[test]
fn private_entry_cannot_escape_its_app_bundle() {
    let temp = crate::data_paths::scratch(&format!("desktop-agent-link-{}", uuid::Uuid::new_v4()))
        .unwrap();
    let c = Candidate {
        root: temp.path().join("app"),
        entry: "agent",
        marker: "gui",
    };
    std::fs::create_dir(&c.root).unwrap();
    std::fs::write(c.root.join(c.marker), "GUI").unwrap();
    std::os::unix::fs::symlink("/bin/sh", c.root.join(c.entry)).unwrap();
    assert!(entry(&c).is_none());
}

#[cfg(unix)]
#[tokio::test]
async fn bundled_acp_probe_preserves_flags_and_environment_without_creating_sessions() {
    use std::os::unix::fs::PermissionsExt;
    let temp =
        crate::data_paths::scratch(&format!("desktop-agent-acp-{}", uuid::Uuid::new_v4())).unwrap();
    let script = temp.path().join("内置 Agent");
    std::fs::write(&script, "#!/bin/sh\n[ \"$1\" = --acp ] && [ \"$CUSTOM_ACCOUNT\" = existing ] || exit 4\nread request\ncase \"$request\" in *'\"method\":\"initialize\"'*) ;; *) exit 5 ;; esac\nprintf '%s\\n' '{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"protocolVersion\":1,\"agentInfo\":{\"version\":\"3.0.77\"}}}'\nif read unexpected; then printf '%s' \"$unexpected\" > \"$EXTRA_REQUEST\"; fi\n").unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let unexpected = temp.path().join("unexpected");
    let mut a = agent("cline");
    a.command = script.to_str().unwrap().into();
    a.env.insert("CUSTOM_ACCOUNT".into(), "existing".into());
    a.env
        .insert("EXTRA_REQUEST".into(), unexpected.to_str().unwrap().into());
    assert_eq!(
        crate::cli_install::probe::verify_acp(&a, "/usr/bin:/bin")
            .await
            .unwrap(),
        "3.0.77"
    );
    assert!(!unexpected.exists());
    a.args = vec!["app-server".into()];
    assert!(crate::cli_install::probe::verify_acp(&a, "/usr/bin:/bin")
        .await
        .is_err());
}

#[test]
fn hermes_bundled_tools_match_desktop_and_explicit_overrides_are_preserved() {
    let mut a = agent("hermes");
    let entry = PathBuf::from("/apps/Hermes Agent.app/agent-payload/bin/hermes");
    apply(&mut a, entry.to_str().unwrap().into()).unwrap();
    assert_eq!(
        PathBuf::from(&a.env["HERMES_RUNTIME_DIR"]),
        entry.parent().unwrap().parent().unwrap().join("tools")
    );
    a.env
        .insert("HERMES_RUNTIME_DIR".into(), "/custom/tools".into());
    apply(&mut a, entry.to_str().unwrap().into()).unwrap();
    assert_eq!(a.env["HERMES_RUNTIME_DIR"], "/custom/tools");
}


/// Opt-in check against installed vendor apps; no model request or real credentials.
#[cfg(target_os = "macos")]
#[tokio::test]
#[ignore = "requires an installed Hermes Agent desktop app"]
async fn installed_hermes_desktop_uses_the_same_entry_for_detection_and_launch() {
    let id = "hermes".to_string();
    assert!(matches!(id.as_str(), "cline" | "hermes"));
    let temp =
        crate::data_paths::scratch(&format!("desktop-real-{}", uuid::Uuid::new_v4())).unwrap();
    let mut a = agent(&id);
    for (variable, suffix) in [
        ("CLINE_DIR", "config"),
        ("CLINE_DATA_DIR", "data"),
        ("CLINE_HUB_DISCOVERY_PATH", "hub.json"),
        ("HERMES_HOME", "hermes"),
        ("PYTHONPYCACHEPREFIX", "pycache"),
    ] {
        a.env.insert(
            variable.into(),
            temp.path().join(suffix).to_str().unwrap().into(),
        );
    }
    let path = "/usr/bin:/bin:/usr/sbin:/sbin";
    // Exercise the fallback directly without changing any installed CLI links.
    // The ordinary launch path still gives a previously registered CLI priority.
    let mut bundled = a.clone();
    prepare(&mut bundled).unwrap();
    let mut launch = a.clone();
    let search = crate::prepare_agent_launch(&mut launch, path)
        .await
        .unwrap();
    let detection = detect(&a, path).await;
    assert_eq!(detection["installed"], true, "{detection}");
    assert_eq!(detection["desktopBundle"], true);
    assert_eq!(detection["readiness"], "unknown");
    assert_eq!(Some(bundled.command.as_str()), detection["path"].as_str());
    assert_eq!(
        dunce::canonicalize(&launch.command).unwrap(),
        dunce::canonicalize(&bundled.command).unwrap(),
        "a desktop-created CLI alias must resolve to the same bundled runtime"
    );
    assert_eq!(launch.args, a.args);
    for (key, value) in &a.env {
        assert_eq!(launch.env.get(key), Some(value));
    }
    if id == "hermes" {
        assert!(PathBuf::from(&bundled.env["HERMES_RUNTIME_DIR"]).is_dir());
        assert_eq!(
            launch.env.get("HERMES_RUNTIME_DIR"),
            bundled.env.get("HERMES_RUNTIME_DIR")
        );
    }
    assert!(!search.is_empty());
}
