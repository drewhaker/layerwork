# Choose an assistant provider

Open **Settings → AI providers → Manage account**. Switching providers clears the current conversation and attachments. A failed request stops at the chosen provider. Layerwork never falls back to an API account or retries the request on another provider.

| Provider | Authentication and billing |
| --- | --- |
| ChatGPT | Use [ChatGPT sign-in](chatgpt.md) with an eligible account and model. No developer key is used. |
| Claude | Sign in through Claude Code. Verify the active account, model entitlement and billing in the CLI. |
| Gemini | Sign in through Antigravity CLI. Verify the account and billing there before sending. |
| Grok | Supply the xAI API key, an account label and a model ID. API usage may incur charges. |
| AWS Bedrock | Use a [Bedrock API key](https://docs.aws.amazon.com/bedrock/latest/userguide/api-keys-use.html), AWS region and a [Converse](https://docs.aws.amazon.com/bedrock/latest/APIReference/API_runtime_Converse.html) model ID. AWS bills usage. This adapter uses API keys only. |
| Ollama | Run an [Ollama server](https://docs.ollama.com/api/chat) on 127.0.0.1 port 11434. Choose an installed local model. Turn off cloud features in Ollama for offline use. |
| OpenAI-compatible | Choose a trusted HTTPS base URL such as `https://models.example.invalid/v1`. The adapter appends `/chat/completions`. The endpoint receives the API key and request and may charge for use. |

Enter credentials only in the masked field. Layerwork saves account labels, model IDs, regions and base URLs as ordinary settings. Account labels are user-supplied. A saved connection means the configuration is present. Verify account ownership in the provider's own interface.

**Test saved connection** sends a short test message with no project, conversation or photos. API tests can incur charges. A successful test confirms a response using the selected model at that time. When replacing a key or changing the destination, re-enter the key. **Disconnect** removes the local credential without revoking it at the issuer. Rotate or revoke it at the provider if needed.

API keys use the same protected platform vault as ChatGPT registrations. A locked or unavailable credential manager prevents key-based access. Requests bind the credential to a specific provider, endpoint, model, account label and credential revision. Changing these settings invalidates older requests. No provider is contacted when selecting or saving an endpoint.
