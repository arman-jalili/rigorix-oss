//! End-to-end integration test: plan execution → audit query cycle.
//!
//! Spawns the rigorix-mcp binary, sends a rigorix_execute tool call,
//! extracts the execution_id from the response, then sends
//! rigorix_read_audit to verify the audit cycle.
//!
//! @canonical .pi/architecture/modules/execution-tools.md
//! Implements: Acceptance Criterion #12 — end-to-end plan execution → audit

// #1083: approved process-spawning sink — end-to-end test: runs the MCP
// binary under test, fixed argv.
// See `.pi/architecture/modules/tool-system.md#process-spawning-sinks`.
#![allow(clippy::disallowed_types)]

use std::process::{Command, Stdio};

mod common;

use common::send_rpc;

#[test]
fn test_e2e_execute_to_audit_cycle() {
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

    // -----------------------------------------------------------------------
    // Step 1: Initialize the server
    // -----------------------------------------------------------------------
    let resp = send_rpc(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","clientInfo":{"name":"e2e-test","version":"1.0"},"capabilities":{}}}"#,
        &mut stdin,
        &mut stdout,
    );
    let parsed: serde_json::Value =
        serde_json::from_str(&resp).expect("Initialize response should be valid JSON");
    assert_eq!(parsed["id"], 1, "Initialize should succeed");

    // -----------------------------------------------------------------------
    // Step 2: Register a template first (real engine requires it)
    // -----------------------------------------------------------------------
    let resp = send_rpc(
        r#"{
            "jsonrpc":"2.0",
            "id":2,
            "method":"tools/call",
            "params":{
                "name":"rigorix_create_template",
                "arguments":{
                    "name":"e2e-test-plan",
                    "plan":{
                        "name":"e2e-test-plan",
                        "description":"End-to-end test plan",
                        "version":"1.0.0",
                        "tags":[],
                        "steps":[
                            {
                                "name":"step-1",
                                "tool":"test_tool",
                                "parameters":{},
                                "requires_approval":false,
                                "description":"Test step"
                            }
                        ],
                        "metadata":{},
                        "created_at":"2026-07-12T00:00:00Z",
                        "updated_at":"2026-07-12T00:00:00Z"
                    },
                    "overwrite":true
                }
            }
        }"#,
        &mut stdin,
        &mut stdout,
    );
    let parsed: serde_json::Value =
        serde_json::from_str(&resp).expect("Template create response should be valid JSON");
    assert!(
        !parsed["result"]["isError"].as_bool().unwrap_or(true),
        "Template creation should succeed, got: {:?}",
        parsed
    );

    // -----------------------------------------------------------------------
    // Step 3: Execute a plan via the template name
    // -----------------------------------------------------------------------
    let resp = send_rpc(
        r#"{
            "jsonrpc":"2.0",
            "id":3,
            "method":"tools/call",
            "params":{
                "name":"rigorix_execute",
                "arguments":{
                    "plan":{
                        "name":"e2e-test-plan",
                        "description":"End-to-end test plan",
                        "version":"1.0.0",
                        "tags":[],
                        "steps":[
                            {
                                "name":"step-1",
                                "tool":"test_tool",
                                "parameters":{},
                                "requires_approval":false,
                                "description":"Test step"
                            }
                        ],
                        "metadata":{},
                        "created_at":"2026-07-12T00:00:00Z",
                        "updated_at":"2026-07-12T00:00:00Z"
                    }
                }
            }
        }"#,
        &mut stdin,
        &mut stdout,
    );
    let parsed: serde_json::Value =
        serde_json::from_str(&resp).expect("Execute response should be valid JSON");
    assert_eq!(parsed["id"], 3, "Execute should have matching id");
    assert!(
        !parsed["result"]["isError"].as_bool().unwrap_or(true),
        "Execute should succeed, got: {:?}",
        parsed
    );

    // Extract execution_id from the response content
    let content_text = parsed["result"]["content"][0]["text"]
        .as_str()
        .expect("Execute response should have text content");
    let content_json: serde_json::Value =
        serde_json::from_str(content_text).expect("Content should be valid JSON");
    let execution_id = content_json["execution_id"]
        .as_str()
        .expect("Execute result should contain execution_id")
        .to_string();

    assert!(!execution_id.is_empty(), "execution_id should not be empty");

    // -----------------------------------------------------------------------
    // Step 3: Read audit trail with the execution_id
    // -----------------------------------------------------------------------
    let read_audit = format!(
        r#"{{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{{"name":"rigorix_read_audit","arguments":{{"execution_id":"{}","format":"json"}}}}}}"#,
        execution_id
    );
    let resp = send_rpc(&read_audit, &mut stdin, &mut stdout);
    let parsed: serde_json::Value =
        serde_json::from_str(&resp).expect("Read audit response should be valid JSON");
    assert_eq!(parsed["id"], 3, "Read audit should have matching id");
    assert!(
        !parsed["result"]["isError"].as_bool().unwrap_or(true),
        "Read audit should succeed, got: {:?}",
        parsed
    );

    // Parse the JSON audit response and verify execution_id matches
    let audit_text = parsed["result"]["content"][0]["text"]
        .as_str()
        .expect("Audit response should have text content");
    let audit_json: Result<serde_json::Value, _> = serde_json::from_str(audit_text);
    match audit_json {
        Ok(ref json) => {
            let reported_id = json["execution_id"]
                .as_str()
                .unwrap_or("no-id-field")
                .to_string();
            assert_eq!(
                reported_id, execution_id,
                "Audit execution_id should match the execute result"
            );
        }
        Err(e) => {
            panic!(
                "Audit response text should be valid JSON, got error: {}. Text: {}",
                e, audit_text
            );
        }
    }

    // -----------------------------------------------------------------------
    // Step 4: Verify the end-to-end cycle is complete
    // -----------------------------------------------------------------------

    // Clean up
    drop(stdin);
    let _ = child.wait();
}

#[test]
fn test_e2e_tools_list_contains_all_tools() {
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

    // Initialize
    let _ = send_rpc(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        &mut stdin,
        &mut stdout,
    );

    // List tools
    let resp = send_rpc(
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#,
        &mut stdin,
        &mut stdout,
    );
    let parsed: serde_json::Value =
        serde_json::from_str(&resp).expect("Response should be valid JSON");
    let tools = parsed["result"]["tools"]
        .as_array()
        .expect("tools should be an array");

    // Verify the OSS tools are present
    let names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();

    let expected: &[&str] = &[
        "rigorix_execute",
        "rigorix_validate_plan",
        "rigorix_check_enforcement",
        "rigorix_approve_execution",
        "rigorix_read_audit",
        "rigorix_list_audits",
        "rigorix_audit_summary",
        "rigorix_audit_authority_facts",
        "rigorix_list_templates",
        "rigorix_get_template",
        "rigorix_create_template",
        "rigorix_validate_template",
        "rigorix_get_usage_guide",
    ];

    for tool in expected {
        assert!(
            names.contains(tool),
            "Missing tool '{}' in tools/list. Got: {:?}",
            tool,
            names
        );
    }

    assert_eq!(
        names.len(),
        15,
        "Should have exactly 15 tools, got {}",
        names.len()
    );

    drop(stdin);
    let _ = child.wait();
}

#[test]
fn test_e2e_create_template_then_get_template() {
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

    // Initialize
    let _ = send_rpc(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        &mut stdin,
        &mut stdout,
    );

    // Create a template (PlanTemplate deserialization requires created_at/updated_at)
    let resp = send_rpc(
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"rigorix_create_template","arguments":{"name":"e2e-test-template","plan":{"name":"e2e-test-template","description":"E2E test template","version":"1.0.0","steps":[{"name":"step-1","tool":"test_tool","parameters":{},"requires_approval":false,"description":"Test step"}],"created_at":"2026-01-01T00:00:00Z","updated_at":"2026-01-01T00:00:00Z"}}}}"#,
        &mut stdin,
        &mut stdout,
    );
    let parsed: serde_json::Value =
        serde_json::from_str(&resp).expect("Create response should be valid JSON");
    assert_eq!(parsed["id"], 2);
    assert!(
        !parsed["result"]["isError"].as_bool().unwrap_or(true),
        "Create template should succeed, got: {:?}",
        parsed
    );

    // Get the template
    let resp = send_rpc(
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"rigorix_get_template","arguments":{"name":"e2e-test-template"}}}"#,
        &mut stdin,
        &mut stdout,
    );
    let parsed: serde_json::Value =
        serde_json::from_str(&resp).expect("Get response should be valid JSON");
    assert_eq!(parsed["id"], 3);
    assert!(
        !parsed["result"]["isError"].as_bool().unwrap_or(true),
        "Get template should succeed, got: {:?}",
        parsed
    );

    // Verify we got our template back
    let content_text = parsed["result"]["content"][0]["text"]
        .as_str()
        .expect("Get response should have text content");
    assert!(
        content_text.contains("e2e-test-template"),
        "Get should return the created template"
    );

    // Clean up the template file
    let template_path = std::path::Path::new(".rigorix/templates/e2e-test-template.toml");
    if template_path.exists() {
        let _ = std::fs::remove_file(template_path);
    }

    drop(stdin);
    let _ = child.wait();
}
