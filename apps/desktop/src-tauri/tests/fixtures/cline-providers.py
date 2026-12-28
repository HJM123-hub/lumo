#!/usr/bin/env python3
"""Cline's one-provider-per-process ACP catalog and saved-key routing."""
import json
import os
import sys

assert sys.argv[1:] == ["--acp"]
provider = os.environ["CLINE_PROVIDER"]
key = os.environ["CLINE_API_KEY"]
assert key == provider + "-fixture-key"

def send(value):
    print(json.dumps(value), flush=True)

for line in sys.stdin:
    request = json.loads(line)
    method = request.get("method")
    result = {}
    if method == "initialize":
        result = {"protocolVersion": 1, "agentCapabilities": {"loadSession": True}}
    elif method in ("session/new", "session/load"):
        result = {"sessionId": "cline-fixture", "models": {
            "currentModelId": "shared-model", "availableModels": [{"modelId": "shared-model", "name": "Shared Model"}]
        }}
    elif method in ("session/set_model", "session/set_config_option"):
        model = request["params"].get("modelId", request["params"].get("value"))
        assert model == "shared-model", "provider-qualified ids must be unwrapped before reaching Cline"
    elif method == "session/prompt":
        send({"jsonrpc": "2.0", "method": "session/update", "params": {
            "sessionId": "cline-fixture", "update": {"sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": "PROVIDER=" + provider + ";KEY=" + key}}
        }})
        result = {"stopReason": "end_turn"}
    if "id" in request:
        send({"jsonrpc": "2.0", "id": request["id"], "result": result})
