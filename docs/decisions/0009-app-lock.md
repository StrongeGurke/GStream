# 0009 App lock

**Choice:** a PIN whose salted PBKDF2-HMAC-SHA256 (600,000 iterations, as OWASP asks) lies in the Windows
Credential Manager. Wrong tries make the next one wait, longer each time. A forgotten PIN is solved by signing
out of every account.

**Why not in the settings file:** editing it would open the app.

**Limits:** it keeps others at the same PC out of the app. Whoever can read or delete the Windows user's
credentials (an administrator, malware) gets past it, and it encrypts nothing.
