# Changelog

## 0.15.0 (2026-11-29)

### Changed

- The SDK sends the four Turn operations under `/v1/turns/`. Chat create, chat resume, the tool approval continuation and generation use these paths, and the other Session routes keep theirs. The SDK needs a platform that serves the new paths.

  | Operation | Old path | New path |
  | --- | --- | --- |
  | Chat create | `POST /v1/agents/{agentId}/sessions` | `POST /v1/turns/agents/{agentId}/sessions` |
  | Chat resume | `POST /v1/agents/{agentId}/sessions/{sessionId}` | `POST /v1/turns/agents/{agentId}/sessions/{sessionId}` |
  | Tool approval continuation | `POST /v1/agents/{agentId}/sessions/{sessionId}/tool-approvals/continue` | `POST /v1/turns/agents/{agentId}/sessions/{sessionId}/tool-approvals/continue` |
  | Generation | `POST /v1/agents/{agentId}/generation` | `POST /v1/turns/agents/{agentId}/generation` |

## 0.14.0 (2026-11-28)

### Added

- Usage buckets and totals now carry `costUsd` and `unpricedTurnCount`, as `cost_usd` and `unpriced_turn_count` on `UsageBucket` and `UsageTotals`.

## 0.13.0 (2026-11-21)

The API's shapes follow one rule per subject, so a list, a record, a retry and a missing record read the same on every resource. Each change below breaks the call it names, and ships in one release without a deprecation step because the platform has no production users yet.

### Changed

- Every list returns its records in `data`. `ProviderList`, `ProviderModelList`, `McpConnectionList`, `ChatConnectionList` and `McpAttachmentList` name the field `data` where they named it `providers`, `models`, `mcp_connections`, `chat_connections` and `mcp_attachments`. `merchant_bindings().list()` and `merchant_usage_events().list()` return the common `Page`, with `data` and `next_cursor`, where they returned `bindings` and `events`. `skills().copy(..)` returns a `SkillCopyResultList` whose `data` holds the results, in place of a bare `Vec`. `BindingsPage` and `UsageEventsPage` are gone.

  ```rust
  // Before
  let providers = client.providers().list().await?.providers;
  let bindings = client.merchant_bindings().list().await?.bindings;
  let results = client.agent(agent_id).skills().copy(skill_id, [to]).await?;
  // After
  let providers = client.providers().list().await?.data;
  let bindings = client.merchant_bindings().list().await?.data;
  let results = client.agent(agent_id).skills().copy(skill_id, [to]).await?.data;
  ```

- A single record comes back bare in the response: memories, merchant bindings, merchant usage events and their summary, and the merchant connection from `create` and `update`. These methods already returned the record itself, so no call changes. `merchant_connection().get()` still returns an `Option`, `None` while you have no connection.
- `sessions().submit_input(..)` returns a `SubmittedInput` whose `input` is the receipt, where the API sent it as `data`.
- `Artifact::id` is the artifact's ID, where it was `artifact_id`. Methods still take an `artifact_id`.

  ```rust
  // Before
  let id = artifact.artifact_id;
  // After
  let id = artifact.id;
  ```

- `Provider`, `ProviderSummary`, `McpConnection`, `Session`, `SessionDetail`, `LatestSession`, `MerchantConnection` and `MerchantUsageEvent` carry `tenant_id`, like every other record.
- `agents().update(..)` and `workspaces().update(..)` send `PATCH`, since they change only the fields you send.
- `agents().delete(agent_id, delete_artifacts)` names its flag `delete_artifacts`, as `sessions().delete(..)` does, and sends it as `deleteArtifacts`. It was `include_artifacts`.
- `tasks().create(..)` and `tasks().submit(..)` send `.idempotency_key(key)` as the `Idempotency-Key` header, as skills and forks do; `submit` sends no body. The option keeps its name.
- A record the path names answers `404 not_found` when it is missing: a provider, a workspace, a skill, the merchant connection, a merchant binding or a merchant usage event. A record a request reaches through another keeps its own code, such as `provider_not_found` for an agent's provider on a turn. An MCP connection an agent lists answers `404 mcp_connection_not_found`, and a model its provider does not offer answers `422 model_not_found`, where it answered `400`. `sessions().list(agent_id)` answers `404 not_found` for an agent that does not exist, where it returned an empty page.

  ```rust
  match client.agent(agent_id).skills().get(skill_id).await {
      // Before: Err(error) if error.code() == Some(&ErrorCode::SkillNotFound)
      Err(error) if error.code() == Some(&ErrorCode::NotFound) => { /* ... */ }
      other => { other?; }
  }
  ```

### Added

- `artifacts().list().limit(n)` sets the page size, from 1 to 100. It stays 50 by default.
- `ErrorCode::McpConnectionNotFound` (`mcp_connection_not_found`).

### Removed

- `ErrorCode::SkillNotFound`, `MerchantConnectionNotFound`, `MerchantBindingNotFound`, `MerchantEventNotFound` and `AgentMcpConnectionNotFound`. Match `ErrorCode::NotFound`, or `ErrorCode::McpConnectionNotFound` for an agent's MCP connection.

## 0.12.0 (2026-11-21)

### Removed

- `AgentConfig`, the configuration a session or task run saved, no longer has `metadata`: the API stopped saving the agent's metadata with it. The session and the task run keep their own `metadata`. For the agent's, read the agent with the task run's `agent_id`, or the agent ID you read the session with.

### Changed

- `metadata` sent to the API is at most 128 KiB as JSON on every resource that takes it. The API answers a larger value with `validation_failed`.

## 0.11.0 (2026-11-18)

### Added

- `ErrorCode::ToolApprovalOutdated` (`tool_approval_outdated`). When an agent's connections, skills or workspace change while a tool approval waits, `continue_chat()` still answers with a `200` stream, and the approved tool does not run. The stream sends a `data-ba-error` event whose `data.code` is this code before its `error` chunk, and both carry the same message. Send the user's message again. Before, the stream had only an `error` chunk that said the agent hit an error during generation.

- `.idempotency_key(key)` on `skills().create(..)`, `skills().upload(..)` and `skills().copy(..)`. It sends the `Idempotency-Key` header, 1 to 200 characters, so a retry after a lost response returns the skill the first request created instead of `skill_name_conflict`. Repeating a copy returns the copy each destination already has as `Created`. The same key with different content answers `409 idempotency_conflict`, and for a copy that destination is a `Failed` result with that code. An agent remembers a key for as long as its skill exists, so deleting the skill frees the key. Without the call nothing changes, and an empty key or one that is not a valid header value is `Error::InvalidArgument` before any request.

## 0.10.0 (2026-11-13)

### Added

- `auto_approval_model` on agents. It is the model, on the agent's own provider, that reviews tool calls whose approval is `auto`; `None` means the agent's own model reviews them. `Agent::auto_approval_model` and `AgentConfig::auto_approval_model` (the snapshot on sessions and task runs) hold it. `client.agents().create(..).auto_approval_model(model)` and `client.agents().update(..).auto_approval_model(model)` set it, and `update(..).clear_auto_approval_model()` removes it. It needs a provider and model, and changing the agent's provider without sending it resets it to `None`.

## 0.9.0 (2026-11-13)

### Added

- `relay::ChatRelay`, the backend endpoint of `useBlazingAgentsChat`, so a Rust backend no longer hand-writes it. `ChatRelay::new(client, resolve_context)` takes your sign-in check. It returns a `RelayContext` (the Agent ID and End-user ID, with optional `functions` and `metadata`), `None` for a request nobody is signed in to, which answers `401`, or an error, which answers `500` so an outage does not sign users out. `relay.handle(request)` then answers the browser's `chat`, `history` and `steer` requests as that End-user, Tool approval rounds included. It takes any `http::Request` whose body implements `http_body::Body` and returns an `http::Response<RelayBody>`, a body that is both an `http_body::Body` and a `Stream` of bytes, so an axum handler is `relay.handle(request).await`. The crate now depends on `http-body` and `http-body-util`. A client that disconnects drops the response and cancels the Turn. The `chat_relay` example is now a `ChatRelay` for `useBlazingAgentsChat` instead of a hand-written `useChat` relay.

## 0.8.0 (2026-11-09)

### Added

- `ErrorCode::McpConnectionNeedsAuth` (`mcp_connection_needs_auth`). A chat turn, resume, tool-approval continuation or generation whose agent has an attached MCP connection with status `needs_auth` fails with `409 mcp_connection_needs_auth` before the model runs. The message names the connection, and `details()` holds `connections`, a list of `{ connectionId, status }`. Reconnect the connection; retrying fails until then. A task run that fails this way ends `blocked` with this error code. A turn's `502 mcp_connection_discovery_failed` now names its connection the same way, with `status` `error`.

## 0.7.0 (2026-11-09)

### Added

- `ErrorCode::AgentDeleting` (`agent_deleting`). While a delete of an agent that also deletes its artifacts runs, a new chat turn, resume, tool-approval continuation, generation or task run for that agent fails with `409 agent_deleting`. If that delete failed, the agent keeps refusing work until you send the delete again, which finishes it.

### Fixed

- An empty credential string is no longer treated as a submitted secret. Creating a Provider with an empty `api_key` (or another empty credential) used to fail with `Error::CredentialEcho` when the response held any empty string, and to replace those empty strings with `[REDACTED]` on errors. Empty secrets are now ignored for both checks.

## 0.6.0 (2026-10-27)

### Added

- `AgentTool::WebFetch` (`web_fetch`) joins the Agent tool catalog (`AGENT_TOOLS`). It reads a public web page or text document by URL and returns markdown, and needs no Workspace. Like every tool it is off until you list it in `tools`, and an approval policy can name it. `web_fetch` is now a reserved function name. The `web` group description now reads "Search the public web and read pages by URL."

### Fixed

- A credential-bearing call now fails with `Error::CredentialEcho` when the response carries a `credential` property, such as a merchant connection returning its stored key. The SDK previously caught only a `credential` value it had just submitted.

### Removed

The platform has no production users yet, so both removals ship in one release without a deprecation step.

- Tenant quotas. The API no longer has a monthly token or request limit on Tenant settings, so `TenantSettings::quota`, `tenant::Quota`, `tenant::QuotaInput`, the `quota` and `clear_quota` setters of `client.tenant().update()` and `ErrorCode::QuotaExceeded` are gone. Delete the call and stop matching `quota_exceeded`. Model spending limits (`client.tenant().update_spending_limit`) stay:

  ```rust
  // Before
  client
      .tenant()
      .update()
      .quota(QuotaInput::new(1).monthly_token_limit(5_000_000))
      .await?;
  // After
  client.tenant().update().name("Acme").await?;
  ```

- The MCP connection `oauth_client_credentials` auth type. `NewMcpConnection::OAuthClientCredentials`, `McpReconnect::OAuthClientCredentials` and `McpAuthType::OAuthClientCredentials` are gone. Connect the server with `Bearer` and a token you issue, or with `OAuthAuthorizationCode`, which is saved as `needs_auth` until an admin signs in through the dashboard and keeps its optional `client` and `scope`:

  ```rust
  // Before
  NewMcpConnection::OAuthClientCredentials {
      name: "Docs".to_owned(),
      url: "https://mcp.example.com/mcp".to_owned(),
      client: OAuthClient::new("client-42", "secret"),
      scope: None,
  }
  // After
  NewMcpConnection::Bearer {
      name: "Docs".to_owned(),
      url: "https://mcp.example.com/mcp".to_owned(),
      bearer_token: token,
  }
  ```

## 0.5.0 (2026-10-22)

### Changed

- Memory docs say a general memory is seen by unscoped turns only; a turn made through `for_user` sees only its end user's memories.

### Removed

- `MerchantUsageEvent::workflow_issue` and `MerchantWorkflowIssue`. The API
  no longer sends `workflowIssue`, and the SDK ignores it if it appears. Read
  `next_action` instead. It is `MerchantNextAction::Retry` for a `pending`
  event whose automatic delivery has stopped, which is when `workflow_issue`
  was set:

  ```rust
  // Before
  if event.workflow_issue.is_some() {
      client.merchant_usage_events().retry(event.id.clone()).await?;
  }
  // After
  if event.next_action == MerchantNextAction::Retry {
      client.merchant_usage_events().retry(event.id.clone()).await?;
  }
  ```

## 0.4.1 (2026-10-22)

### Changed

- The vendored contract now matches the platform, which no longer sends the
  merchant connection `status`, the usage summary counts `uncertain` and
  `unmapped`, or the steer receipt states `delivered` and `uncertain`. The SDK
  stopped reading them in 0.4.0, so no code changes.

## 0.4.0 (2026-10-22)

### Removed

- Chat delivery listing and repair: `Client::chat_deliveries`,
  `ChatDeliveries`, `chat_connections().deliveries()`,
  `chat_connections().repair_delivery()`, `ChatDelivery`,
  `TenantChatDelivery`, `ChatDeliveryResult`, `ChatDeliveryKind`,
  `ChatDeliveryStatus`, `ChatDeliveryListStatus` and `ids::ChatDeliveryId`.
  The API no longer keeps a delivery outbox: the turn that answers a Slack or
  Telegram message posts the reply itself, and a reply that still fails stays
  in the session transcript. Delete calls to these methods; read the reply
  from the session with `sessions().messages()`.
- `merchant_usage_events().release()`, `MerchantUsageEventStatus::Unmapped`,
  `MerchantNextAction::BindAndRelease`, `MerchantUsageCounts::unmapped` and
  `ErrorCode::MerchantBindingRequired`. Usage from an end user with no
  customer binding is now recorded once as `discarded`, with
  `last_error_code` `MERCHANT_CUSTOMER_UNMAPPED`, and is never billed later.
  Bind the end user before their first turn, or enable the connection's guard
  so their turn is refused with `ErrorCode::MerchantCustomerUnmapped`.
- `MerchantConnectionStatus`, `MerchantConnection::status` and
  `merchant_connection().update().status()`. A connection has no
  `disconnected` state; to pause billing, replace
  `.update().status(MerchantConnectionStatus::Disconnected)` with
  `tenant().update().monetization_enabled(false)`.
- `MerchantUsageEventStatus::Uncertain` and `MerchantUsageCounts::uncertain`.
  An event whose delivery keeps failing ends `failed`, and
  `merchant_usage_events().retry()` is safe because providers drop
  duplicates by the event ID. Match `Failed` where you matched `Uncertain`.
- `InputState::Delivered` and `InputState::Uncertain`. A steer receipt is
  `accepted`, `committed` or `not_placed`. Treat `Delivered` as `Accepted`
  (wait), and `Uncertain` as `NotPlaced` (send the message again with
  `Client::chat`).
- `SpendingLimitPeriod::reserved_usd`. Spending is no longer reserved before
  a model request: the platform checks the spend before each request and
  adds the cost after it, and `available_usd` is the amount minus the spend.
  Delete reads of `reserved_usd`.
- `ErrorCode::CheckoutEvidenceMismatch`. The API never returns it; delete
  match arms or comparisons that name it.

### Added

- `ErrorCode::AgentBusy`. `agents().delete()` fails with it while the agent
  has a running turn or a queued or running task run.

### Changed

- `workspaces().delete()` returns once the workspace and its files are
  deleted (the API answers `204`, not `202`).
- `merchant_connection().retire()` fails with `merchant_connection_in_use`
  while a turn on the connection runs or one of its events is `pending`.

## 0.3.0 (2026-10-19)

- `TaskRun::error_code` is the `ErrorCode` a `blocked` or `failed` run ended
  with, such as `ErrorCode::UsageCreditRequired`, `ErrorCode::QuotaExceeded`
  or `ErrorCode::ProviderRequired`. It is `None` for every other run and for a
  failure without a code; `error` still carries the message.
  `tasks().get_run()` and `tasks().list_runs()` return it.

## 0.2.0 (2026-10-19)

- The built-in tool catalog moved from `agents` to the new `agent_tools`
  module, generated from the API contract: `BuiltinToolName`,
  `AgentToolGroupTag`, `AgentToolFileAccessTag`, `AgentToolGroup`,
  `AGENT_TOOL_GROUPS`, `AgentToolDefinition` and `AGENT_TOOLS`. Change
  `use blazing_agents::agents::{AGENT_TOOLS, BuiltinToolName}` to
  `use blazing_agents::agent_tools::{AGENT_TOOLS, BuiltinToolName}`.
- Every operation the API contract marks credential-bearing now fails with
  `Error::CredentialEcho` when its response carries a credential field or
  echoes a submitted secret. `chat_connections().deliveries()`,
  `chat_deliveries().list()` and `chat_connections().repair_delivery()` are
  newly checked.

## 0.1.0 (2026-10-17)

- Initial release.
- `agents::AGENT_TOOLS` and `agents::AGENT_TOOL_GROUPS` list the built-in
  tools with a description, `requires_workspace`, a `group`, and, on file
  operation tools, a `file_access` of `file_read`, `file_write` or `execute`.
  An agent whose file tools are all `file_read` cannot change workspace files.
- `Client` and `UserClient` scopes: `client.for_user(user_id)` sends the end
  user's ID on every request and has no tenant administration methods.
- One method per `/v1` operation across agents, workspaces, skills, providers,
  MCP connections, prompts, memories, sessions, artifacts, tasks, chat
  connections and deliveries, merchant, usage, and tenant. Every method
  returns a `Call` that `.await` sends, with per-call timeouts, headers and
  client request IDs.
- `chat`, `regenerate` and `continue_chat` stream AI SDK UI message stream
  events, ready to relay to `useChat`. `.functions(...)` attaches backend
  functions the agent calls during the turn. `continue_chat` takes an approval
  round's `chat::ToolApprovalDecision` values, and
  `sessions().tool_approvals()` reports each one's
  `sessions::ToolApprovalStatus`.
- `workspaces().delete()` returns a `WorkspaceDeletion`: `Completed` once the
  workspace is gone, or `Pending` while cleanup continues in the background.
- `UserPart` text and file parts keep fields the SDK does not model, such as
  `filename` and `providerMetadata`, and send them back unchanged, so relaying
  a browser message loses nothing.
- `completion`/`completion_stream` and `object`/`object_stream` generate text
  and structured objects, buffered or streamed; `ObjectSchema::derive()`
  builds the schema with schemars.
- `.pages()` and `.items()` walk list results lazily; uploads go through
  `Upload` and downloads stream through `Download`.
- Typed `Error` variants redact submitted credentials, and `on_response`
  observes every response.
