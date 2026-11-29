// Stdio integration test — TDD Red→Green→Refactor
//
// @canonical .pi/architecture/modules/mcp-server.md#transport
// Implements: stdio integration — send JSON-RPC, verify response
//
// Spawns the rigorix-mcp binary, sends newline-delimited JSON-RPC messages
// via stdin, reads responses from stdout, and verifies the protocol.

// #1083: approved process-spawning sink — integration test: runs the MCP
// server binary and speaks JSON-RPC to it.
// See `.pi/architecture/modules/tool-system.md#process-spawning-sinks`.
#![allow(clippy::disallowed_types)]

use std::process::{Command, Stdio};

mod common;

use common::send_rpc;

#[test]
fn test_stdio_initialize_handshake() {
    // #1676: the server is started in its **own** directory. It resolves `.rigorix/` from the working
    // directory, so a child started here used to write templates into this repository — which means a
    // test that ran this suite twice concurrently made the two runs race on one template file, and a
    // test that wrote into the tree it was testing described the tree only while nothing else ran.
    let workspace = tempfile::tempdir().expect("a directory for this server");
    let mut child = Command::new(env!("CARGO_BIN_EXE_rigorix-mcp"))
        .current_dir(workspace.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("Failed to spawn rigorix-mcp");

    let mut stdin = child.stdin.take().expect("Failed to open stdin");
    let mut stdout = child.stdout.take().expect("Failed to open stdout");
    common::set_nonblocking(&stdout);

    // Send initialize
    let response = send_rpc(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","clientInfo":{"name":"test-client","version":"1.0"},"capabilities":{}}}"#,
        &mut stdin,
        &mut stdout,
    );

    let parsed: serde_json::Value =
        serde_json::from_str(&response).expect("Response should be valid JSON");

    // Verify it's a success response
    assert_eq!(parsed["jsonrpc"], "2.0");
    assert_eq!(parsed["id"], 1);

    // Verify protocol version
    assert_eq!(
        parsed["result"]["protocolVersion"], "2025-03-26",
        "Should return negotiated protocol version"
    );

    // Verify capabilities
    assert!(
        parsed["result"]["capabilities"].is_object(),
        "Should have capabilities object"
    );

    // Verify server info
    assert_eq!(
        parsed["result"]["serverInfo"]["name"], "Rigorix MCP Gateway",
        "Should return server name"
    );
    assert_eq!(
        parsed["result"]["serverInfo"]["version"], "0.1.0",
        "Should return server version"
    );

    // Clean up
    drop(stdin);
    let _ = child.wait();
}

#[test]
fn test_stdio_list_tools() {
    // #1676: the server is started in its **own** directory. It resolves `.rigorix/` from the working
    // directory, so a child started here used to write templates into this repository — which means a
    // test that ran this suite twice concurrently made the two runs race on one template file, and a
    // test that wrote into the tree it was testing described the tree only while nothing else ran.
    let workspace = tempfile::tempdir().expect("a directory for this server");
    let mut child = Command::new(env!("CARGO_BIN_EXE_rigorix-mcp"))
        .current_dir(workspace.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("Failed to spawn rigorix-mcp");

    let mut stdin = child.stdin.take().expect("Failed to open stdin");
    let mut stdout = child.stdout.take().expect("Failed to open stdout");
    common::set_nonblocking(&stdout);

    // Send tools/list
    let response = send_rpc(
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#,
        &mut stdin,
        &mut stdout,
    );

    let parsed: serde_json::Value =
        serde_json::from_str(&response).expect("Response should be valid JSON");

    assert_eq!(parsed["jsonrpc"], "2.0");
    assert_eq!(parsed["id"], 2);

    // Verify tools returns all 15 registered OSS tool descriptors
    let tools = parsed["result"]["tools"]
        .as_array()
        .expect("tools should be an array");
    assert_eq!(
        tools.len(),
        15,
        "tools/list should return 15 registered tool descriptors, got {}",
        tools.len()
    );

    // Verify tool names are correct
    let names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
    assert!(
        names.contains(&"rigorix_execute"),
        "Missing rigorix_execute"
    );
    assert!(
        names.contains(&"rigorix_validate_plan"),
        "Missing rigorix_validate_plan"
    );
    assert!(
        names.contains(&"rigorix_check_enforcement"),
        "Missing rigorix_check_enforcement"
    );
    assert!(
        names.contains(&"rigorix_read_audit"),
        "Missing rigorix_read_audit"
    );
    assert!(
        names.contains(&"rigorix_list_audits"),
        "Missing rigorix_list_audits"
    );
    assert!(
        names.contains(&"rigorix_audit_summary"),
        "Missing rigorix_audit_summary"
    );
    assert!(
        names.contains(&"rigorix_list_templates"),
        "Missing rigorix_list_templates"
    );
    assert!(
        names.contains(&"rigorix_get_template"),
        "Missing rigorix_get_template"
    );
    assert!(
        names.contains(&"rigorix_create_template"),
        "Missing rigorix_create_template"
    );
    assert!(
        names.contains(&"rigorix_validate_template"),
        "Missing rigorix_validate_template"
    );

    drop(stdin);
    let _ = child.wait();
}

#[test]
fn test_stdio_list_resources() {
    // #1676: the server is started in its **own** directory. It resolves `.rigorix/` from the working
    // directory, so a child started here used to write templates into this repository — which means a
    // test that ran this suite twice concurrently made the two runs race on one template file, and a
    // test that wrote into the tree it was testing described the tree only while nothing else ran.
    let workspace = tempfile::tempdir().expect("a directory for this server");
    let mut child = Command::new(env!("CARGO_BIN_EXE_rigorix-mcp"))
        .current_dir(workspace.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("Failed to spawn rigorix-mcp");

    let mut stdin = child.stdin.take().expect("Failed to open stdin");
    let mut stdout = child.stdout.take().expect("Failed to open stdout");
    common::set_nonblocking(&stdout);

    // Send resources/list
    let response = send_rpc(
        r#"{"jsonrpc":"2.0","id":3,"method":"resources/list","params":{}}"#,
        &mut stdin,
        &mut stdout,
    );

    let parsed: serde_json::Value =
        serde_json::from_str(&response).expect("Response should be valid JSON");

    assert_eq!(parsed["jsonrpc"], "2.0");
    assert_eq!(parsed["id"], 3);

    // Verify rigorix:// resource templates
    let resources = parsed["result"]["resources"]
        .as_array()
        .expect("resources should be an array");

    let uris: Vec<&str> = resources.iter().filter_map(|r| r["uri"].as_str()).collect();

    assert!(
        uris.contains(&"rigorix://audit/{id}"),
        "Should expose rigorix://audit/{{id}} resource"
    );
    assert!(
        uris.contains(&"rigorix://templates/{name}"),
        "Should expose rigorix://templates/{{name}} resource"
    );

    // Close the first server before spawning the fixture-backed one.
    drop(stdin);
    let _ = child.wait();

    // resources/read for an advertised template resource must resolve.
    // Point the server at a temp repo with a registered template fixture.
    let tmp = std::env::temp_dir().join(format!("rigorix-res-test-{}", std::process::id()));
    std::fs::create_dir_all(tmp.join(".rigorix/templates")).unwrap();
    std::fs::write(
        tmp.join(".rigorix/templates/echo-template.toml"),
        "schema_version = 1\nid = \"echo-template\"\nname = \"Echo template\"\ndescription = \"test\"\nversion = \"1.0.0\"\n\n[[nodes]]\nid = \"echo\"\nname = \"Echo\"\n[nodes.action]\ntype = \"run_command\"\ncommand = \"echo hi\"\n",
    )
    .unwrap();

    let mut fixture_child = Command::new(env!("CARGO_BIN_EXE_rigorix-mcp"))
        .env("RIGORIX_REPO_ROOT", tmp.to_str().unwrap())
        .current_dir(&tmp)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("Failed to spawn rigorix-mcp");

    let mut stdin = fixture_child.stdin.take().expect("Failed to open stdin");
    let mut stdout = fixture_child.stdout.take().expect("Failed to open stdout");
    common::set_nonblocking(&stdout);

    let read_response = send_rpc(
        r#"{"jsonrpc":"2.0","id":4,"method":"resources/read","params":{"uri":"rigorix://templates/echo-template"}}"#,
        &mut stdin,
        &mut stdout,
    );
    let parsed_read: serde_json::Value =
        serde_json::from_str(&read_response).expect("Response should be valid JSON");
    assert_eq!(parsed_read["id"], 4);
    assert!(
        parsed_read["result"]["contents"].is_array()
            && parsed_read["result"]["contents"][0]["text"]
                .as_str()
                .map(|t| t.contains("echo-template"))
                .unwrap_or(false),
        "resources/read should resolve rigorix://templates/echo-template, got: {read_response}"
    );

    // #1658 item 7: a percent-encoded segment resolves. A URI carries its path encoded, and the lookup
    // used the segment literally, so a client that encoded a character asked for a template named
    // `echo%2Dtemplate` and was told "not found" — a failure about the encoding, reported as if it were
    // about the template.
    let encoded_response = send_rpc(
        r#"{"jsonrpc":"2.0","id":6,"method":"resources/read","params":{"uri":"rigorix://templates/echo%2Dtemplate"}}"#,
        &mut stdin,
        &mut stdout,
    );
    let parsed_encoded: serde_json::Value =
        serde_json::from_str(&encoded_response).expect("Response should be valid JSON");
    assert!(
        parsed_encoded["result"]["contents"][0]["text"]
            .as_str()
            .map(|t| t.contains("echo-template"))
            .unwrap_or(false),
        "a percent-encoded template name must resolve to the same template, got: {encoded_response}"
    );

    // The decode happens **before** validation, so an encoded separator is refused by the same rule that
    // refuses a literal one — it does not reach the store as a name.
    let smuggled_response = send_rpc(
        r#"{"jsonrpc":"2.0","id":7,"method":"resources/read","params":{"uri":"rigorix://templates/..%2F..%2Fetc%2Fpasswd"}}"#,
        &mut stdin,
        &mut stdout,
    );
    let parsed_smuggled: serde_json::Value =
        serde_json::from_str(&smuggled_response).expect("Response should be valid JSON");
    assert!(
        parsed_smuggled["error"].is_object(),
        "an encoded path separator must be refused as malformed, got: {smuggled_response}"
    );

    // An unknown resource must return a proper error — not "not implemented".
    let bad_response = send_rpc(
        r#"{"jsonrpc":"2.0","id":5,"method":"resources/read","params":{"uri":"rigorix://nope/xyz"}}"#,
        &mut stdin,
        &mut stdout,
    );
    let parsed_bad: serde_json::Value =
        serde_json::from_str(&bad_response).expect("Response should be valid JSON");
    assert!(
        parsed_bad["error"].is_object(),
        "unknown resource should error, got: {bad_response}"
    );

    drop(stdin);
    let _ = fixture_child.wait();
}

#[test]
fn test_stdio_list_prompts() {
    // #1676: the server is started in its **own** directory. It resolves `.rigorix/` from the working
    // directory, so a child started here used to write templates into this repository — which means a
    // test that ran this suite twice concurrently made the two runs race on one template file, and a
    // test that wrote into the tree it was testing described the tree only while nothing else ran.
    let workspace = tempfile::tempdir().expect("a directory for this server");
    let mut child = Command::new(env!("CARGO_BIN_EXE_rigorix-mcp"))
        .current_dir(workspace.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("Failed to spawn rigorix-mcp");

    let mut stdin = child.stdin.take().expect("Failed to open stdin");
    let mut stdout = child.stdout.take().expect("Failed to open stdout");
    common::set_nonblocking(&stdout);

    // Send prompts/list
    let response = send_rpc(
        r#"{"jsonrpc":"2.0","id":4,"method":"prompts/list","params":{}}"#,
        &mut stdin,
        &mut stdout,
    );

    let parsed: serde_json::Value =
        serde_json::from_str(&response).expect("Response should be valid JSON");

    assert_eq!(parsed["jsonrpc"], "2.0");
    assert_eq!(parsed["id"], 4);

    // Verify prompt templates
    let prompts = parsed["result"]["prompts"]
        .as_array()
        .expect("prompts should be an array");

    let names: Vec<&str> = prompts.iter().filter_map(|p| p["name"].as_str()).collect();

    assert!(
        names.contains(&"rigorix_introduction"),
        "Should expose rigorix_introduction prompt"
    );

    // prompts/get for the advertised prompt must be implemented (not "not implemented")
    let get_response = send_rpc(
        r#"{"jsonrpc":"2.0","id":5,"method":"prompts/get","params":{"name":"rigorix_introduction"}}"#,
        &mut stdin,
        &mut stdout,
    );
    let parsed_get: serde_json::Value =
        serde_json::from_str(&get_response).expect("Response should be valid JSON");
    assert_eq!(parsed_get["jsonrpc"], "2.0");
    assert_eq!(parsed_get["id"], 5);
    assert!(
        parsed_get["result"]["messages"].is_array(),
        "prompts/get should return messages for rigorix_introduction, got: {get_response}"
    );
    assert!(
        parsed_get["result"]["messages"][0]["content"]["text"]
            .as_str()
            .map(|t| t.contains("Rigorix"))
            .unwrap_or(false),
        "prompt text should mention Rigorix, got: {get_response}"
    );

    drop(stdin);
    let _ = child.wait();
}

#[test]
fn test_stdio_method_not_found() {
    // #1676: the server is started in its **own** directory. It resolves `.rigorix/` from the working
    // directory, so a child started here used to write templates into this repository — which means a
    // test that ran this suite twice concurrently made the two runs race on one template file, and a
    // test that wrote into the tree it was testing described the tree only while nothing else ran.
    let workspace = tempfile::tempdir().expect("a directory for this server");
    let mut child = Command::new(env!("CARGO_BIN_EXE_rigorix-mcp"))
        .current_dir(workspace.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("Failed to spawn rigorix-mcp");

    let mut stdin = child.stdin.take().expect("Failed to open stdin");
    let mut stdout = child.stdout.take().expect("Failed to open stdout");
    common::set_nonblocking(&stdout);

    // Send unknown method
    let response = send_rpc(
        r#"{"jsonrpc":"2.0","id":5,"method":"unknown/method","params":{}}"#,
        &mut stdin,
        &mut stdout,
    );

    let parsed: serde_json::Value =
        serde_json::from_str(&response).expect("Response should be valid JSON");

    assert_eq!(parsed["jsonrpc"], "2.0");
    assert_eq!(parsed["id"], 5);

    // Verify error response
    assert!(
        parsed["error"].is_object(),
        "Should return an error for unknown method"
    );
    assert_eq!(
        parsed["error"]["code"], -32601,
        "Should return MethodNotFound error code (-32601)"
    );

    drop(stdin);
    let _ = child.wait();
}

#[test]
fn test_stdio_parse_error() {
    // #1676: the server is started in its **own** directory. It resolves `.rigorix/` from the working
    // directory, so a child started here used to write templates into this repository — which means a
    // test that ran this suite twice concurrently made the two runs race on one template file, and a
    // test that wrote into the tree it was testing described the tree only while nothing else ran.
    let workspace = tempfile::tempdir().expect("a directory for this server");
    let mut child = Command::new(env!("CARGO_BIN_EXE_rigorix-mcp"))
        .current_dir(workspace.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("Failed to spawn rigorix-mcp");

    let mut stdin = child.stdin.take().expect("Failed to open stdin");
    let mut stdout = child.stdout.take().expect("Failed to open stdout");
    common::set_nonblocking(&stdout);

    // Send malformed JSON
    let response = send_rpc(r#"this is not json"#, &mut stdin, &mut stdout);

    let parsed: serde_json::Value =
        serde_json::from_str(&response).expect("Response should be valid JSON");

    assert_eq!(parsed["jsonrpc"], "2.0");

    // Verify parse error
    assert!(
        parsed["error"].is_object(),
        "Should return an error for malformed JSON"
    );
    assert_eq!(
        parsed["error"]["code"], -32700,
        "Should return ParseError code (-32700)"
    );

    drop(stdin);
    let _ = child.wait();
}
