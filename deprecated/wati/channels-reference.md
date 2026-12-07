### 4.18 WATI (WhatsApp Team Inbox)

```toml
[channels_config.wati]
api_token = "wati-api-token"
api_url = "https://live-mt-server.wati.io"  # Or your WATI server URL
tenant_id = "optional-tenant-id"            # For multi-tenant setups
allowed_numbers = ["*"]
```

**Configuration:**

| Key | Required | Description |
|-----|----------|-------------|
| `api_token` | Yes | WATI API authentication token |
| `api_url` | Yes | WATI API base URL |
| `tenant_id` | No | Tenant identifier for multi-tenant accounts |
| `allowed_numbers` | Recommended | Allowed sender phone numbers (`[]` = deny all, `"*"` = allow all) |

Notes:

- WATI provides a WhatsApp Business API with team collaboration features.
- Similar to WhatsApp Cloud API but WATI-specific endpoints and features.
- Webhook endpoint: `POST /wati`.
- Phone numbers should be in E.164 format (e.g., `+1234567890`).

