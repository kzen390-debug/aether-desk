use app_core::{AppError, AppEvent, AppResult, EventBus, McpToolSpec, PermissionLevel};
use axum::{extract::State, routing::post, Json, Router};
use browser_manager::BrowserManager;
use database::Database;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Debug, Deserialize)]
struct JsonRpcRequest {
    #[allow(dead_code)]
    jsonrpc: Option<String>,
    id: Option<Value>,
    method: String,
    #[serde(default)]
    params: Value,
}

#[derive(Debug, Serialize)]
struct JsonRpcResponse {
    jsonrpc: &'static str,
    id: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<Value>,
}

#[derive(Clone)]
pub struct McpGateway {
    db: Arc<Database>,
    browsers: Arc<BrowserManager>,
    events: EventBus,
}

impl McpGateway {
    pub fn new(db: Arc<Database>, browsers: Arc<BrowserManager>, events: EventBus) -> Self {
        Self { db, browsers, events }
    }

    pub fn builtin_tools(&self) -> Vec<McpToolSpec> {
        vec![
            McpToolSpec {
                name: "browser.list".into(),
                category: "Browser".into(),
                description: "List active persistent Chromium browser instances and their owning agents.".into(),
                min_permission: PermissionLevel::ReadOnly,
                requires_approval: false,
                input_schema: json!({"type": "object", "properties": {}}),
            },
            McpToolSpec {
                name: "browser.launch".into(),
                category: "Browser".into(),
                description: "Launch a persistent Chromium instance for an authorized browser profile.".into(),
                min_permission: PermissionLevel::BrowserInteraction,
                requires_approval: false,
                input_schema: json!({
                    "type": "object",
                    "required": ["profile_id"],
                    "properties": {
                        "profile_id": {"type": "string"},
                        "agent_id": {"type": "string"},
                        "url": {"type": "string"}
                    }
                }),
            },
            McpToolSpec {
                name: "browser.navigate".into(),
                category: "Browser".into(),
                description: "Navigate a running browser instance to a URL.".into(),
                min_permission: PermissionLevel::BrowserInteraction,
                requires_approval: false,
                input_schema: json!({
                    "type": "object",
                    "required": ["instance_id", "url"],
                    "properties": {
                        "instance_id": {"type": "string"},
                        "url": {"type": "string"}
                    }
                }),
            },
            McpToolSpec {
                name: "browser.inspect_tabs".into(),
                category: "Browser".into(),
                description: "Inspect open tabs and titles on a browser instance via CDP.".into(),
                min_permission: PermissionLevel::ReadOnly,
                requires_approval: false,
                input_schema: json!({
                    "type": "object",
                    "required": ["instance_id"],
                    "properties": {"instance_id": {"type": "string"}}
                }),
            },
            McpToolSpec {
                name: "browser.search_history".into(),
                category: "Browser".into(),
                description: "Search browsing history across profiles, agents, and projects.".into(),
                min_permission: PermissionLevel::ReadOnly,
                requires_approval: false,
                input_schema: json!({
                    "type": "object",
                    "required": ["query"],
                    "properties": {"query": {"type": "string"}}
                }),
            },
            McpToolSpec {
                name: "session.list".into(),
                category: "Session".into(),
                description: "List persistent browser profiles and their session sharing policies (never exposes raw passwords).".into(),
                min_permission: PermissionLevel::ReadOnly,
                requires_approval: false,
                input_schema: json!({"type": "object", "properties": {}}),
            },
            McpToolSpec {
                name: "agent.list".into(),
                category: "Agent".into(),
                description: "List all configured Aether Desk agents, their assigned models, and browser profiles.".into(),
                min_permission: PermissionLevel::ReadOnly,
                requires_approval: false,
                input_schema: json!({"type": "object", "properties": {}}),
            },
            McpToolSpec {
                name: "audit.list".into(),
                category: "Security".into(),
                description: "Retrieve recent redacted security and tool execution audit logs.".into(),
                min_permission: PermissionLevel::ReadOnly,
                requires_approval: false,
                input_schema: json!({"type": "object", "properties": {}}),
            },
        ]
    }

    pub async fn invoke_tool(
        &self,
        agent_id: &str,
        tool_name: &str,
        args: Value,
    ) -> AppResult<Value> {
        let tool = self
            .builtin_tools()
            .into_iter()
            .find(|t| t.name == tool_name)
            .ok_or_else(|| AppError::NotFound(format!("MCP tool '{}' not found", tool_name)))?;

        if let Ok(agents) = self.db.list_agents() {
            if let Some(agent) = agents.into_iter().find(|a| a.id == agent_id) {
                if agent.permission_level < tool.min_permission {
                    let _ = self.db.record_audit(
                        "agent",
                        agent_id,
                        tool_name,
                        "mcp-gateway",
                        "denied",
                        "Agent permission level below tool requirement",
                    );
                    self.events.publish(AppEvent::McpToolInvoked {
                        tool_name: tool_name.to_string(),
                        agent_id: agent_id.to_string(),
                        allowed: false,
                    });
                    return Err(AppError::PermissionDenied(format!(
                        "Agent '{}' lacks permission for tool '{}'",
                        agent.name, tool_name
                    )));
                }
            }
        }

        let result = match tool_name {
            "browser.list" => {
                let list = self.browsers.list_instances()?;
                json!({ "instances": list })
            }
            "browser.launch" => {
                let profile_id = args["profile_id"]
                    .as_str()
                    .ok_or_else(|| AppError::InvalidInput("profile_id is required".into()))?;
                let url = args["url"].as_str().map(String::from);
                let aid = args["agent_id"].as_str().map(String::from);
                let info = self.browsers.launch_browser(profile_id, aid, url)?;
                json!({ "instance": info })
            }
            "browser.navigate" => {
                let instance_id = args["instance_id"]
                    .as_str()
                    .ok_or_else(|| AppError::InvalidInput("instance_id is required".into()))?;
                let url = args["url"]
                    .as_str()
                    .ok_or_else(|| AppError::InvalidInput("url is required".into()))?;
                let info = self.browsers.navigate(instance_id, url).await?;
                json!({ "instance": info })
            }
            "browser.inspect_tabs" => {
                let instance_id = args["instance_id"]
                    .as_str()
                    .ok_or_else(|| AppError::InvalidInput("instance_id is required".into()))?;
                let tabs = self.browsers.inspect_tabs(instance_id).await?;
                json!({ "tabs": tabs })
            }
            "browser.search_history" => {
                let query = args["query"].as_str().unwrap_or("");
                let items = self.db.search_browser_history(query, 25)?;
                json!({ "history": items })
            }
            "session.list" => {
                let profiles = self.db.list_browser_profiles()?;
                json!({ "profiles": profiles })
            }
            "agent.list" => {
                let agents = self.db.list_agents()?;
                json!({ "agents": agents })
            }
            "audit.list" => {
                let logs = self.db.list_audit_logs(50)?;
                json!({ "audit_logs": logs })
            }
            _ => return Err(AppError::NotFound(format!("Unhandled tool: {}", tool_name))),
        };

        let _ = self.db.record_audit(
            "agent",
            agent_id,
            tool_name,
            "mcp-gateway",
            "allowed",
            "Tool executed successfully",
        );
        self.events.publish(AppEvent::McpToolInvoked {
            tool_name: tool_name.to_string(),
            agent_id: agent_id.to_string(),
            allowed: true,
        });
        Ok(result)
    }

    pub fn spawn_local_server(self: Arc<Self>, port: u16) {
        tokio::spawn(async move {
            let app = Router::new()
                .route("/mcp", post(handle_mcp_rpc))
                .with_state(self);

            let addr = format!("127.0.0.1:{}", port);
            match tokio::net::TcpListener::bind(&addr).await {
                Ok(listener) => {
                    tracing::info!("Aether Built-in MCP Server listening on http://{}/mcp", addr);
                    let _ = axum::serve(listener, app).await;
                }
                Err(e) => {
                    tracing::warn!("Could not bind built-in MCP server on {}: {}", addr, e);
                }
            }
        });
    }
}

async fn handle_mcp_rpc(
    State(gateway): State<Arc<McpGateway>>,
    Json(req): Json<JsonRpcRequest>,
) -> Json<JsonRpcResponse> {
    let id = req.id.unwrap_or(json!(1));
    match req.method.as_str() {
        "initialize" => Json(JsonRpcResponse {
            jsonrpc: "2.0",
            id,
            result: Some(json!({
                "protocolVersion": "2024-11-05",
                "serverInfo": {
                    "name": "aether-desk-mcp",
                    "version": env!("CARGO_PKG_VERSION")
                },
                "capabilities": {
                    "tools": {}
                }
            })),
            error: None,
        }),
        "tools/list" => {
            let tools: Vec<Value> = gateway
                .builtin_tools()
                .into_iter()
                .map(|t| {
                    json!({
                        "name": t.name,
                        "description": t.description,
                        "inputSchema": t.input_schema
                    })
                })
                .collect();
            Json(JsonRpcResponse {
                jsonrpc: "2.0",
                id,
                result: Some(json!({ "tools": tools })),
                error: None,
            })
        }
        "tools/call" => {
            let name = req.params["name"].as_str().unwrap_or("");
            let args = req.params["arguments"].clone();
            let caller = req.params["_caller_agent_id"]
                .as_str()
                .unwrap_or("external-mcp-client");
            match gateway.invoke_tool(caller, name, args).await {
                Ok(val) => Json(JsonRpcResponse {
                    jsonrpc: "2.0",
                    id,
                    result: Some(json!({
                        "content": [{
                            "type": "text",
                            "text": serde_json::to_string_pretty(&val).unwrap_or_default()
                        }]
                    })),
                    error: None,
                }),
                Err(e) => Json(JsonRpcResponse {
                    jsonrpc: "2.0",
                    id,
                    result: None,
                    error: Some(json!({
                        "code": -32000,
                        "message": e.to_string()
                    })),
                }),
            }
        }
        _ => Json(JsonRpcResponse {
            jsonrpc: "2.0",
            id,
            result: None,
            error: Some(json!({
                "code": -32601,
                "message": format!("Method '{}' not found", req.method)
            })),
        }),
    }
}
