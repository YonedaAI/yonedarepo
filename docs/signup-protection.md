# Signup protection

Dev and production use separate Managed Turnstile widgets and secrets. The existing
website and platform validate proofs through Cloudflare Siteverify; no extra Worker,
queue, periodic probe, or background scan is introduced.

`SIGNUP_PROTECTION=on` requires the `TURNSTILE_SITE_KEY` public variable,
`TURNSTILE_SECRET` secret, and an exact `TURNSTILE_HOSTNAMES` allowlist. Production
accepts only `yonedarepo.com` and `www.yonedarepo.com`; dev accepts only
`dev.yonedarepo.com`. Loopback widget registrations do not authorize proofs on either
deployed backend. Missing configuration or unavailable Siteverify refuses creation.

Email signup validates the `signup` action before account creation. OAuth signup
starts with a same-origin POST and a validated challenge, recorded on the existing
single-use, browser-bound OAuth attempt. Ordinary OAuth GET sign-in still admits an
existing linked account. An unknown identity must use Create account; it cannot
silently bypass the challenge through Sign in. Linking a provider is unchanged.

Native account authorities enforce an initial allowance of three signup attempts per
minute and ten per hour per IP. After proof verification, an email address allows
three attempts per hour; invalid or replayed proofs do not spend that allowance. These are
initial product limits to review against legitimate signup traffic, not measured
capacity. Authority names contain keyed digests, never raw IPs or addresses. Native
single-use proof consumption also fences concurrent redemption while Siteverify's
replay detection converges; internal retries use an adapter-generated request ID.

Accounts created under this policy must confirm their email before creating
repositories or personal API tokens. A provider-verified email satisfies that
requirement. Sessions, Settings, confirmation and recovery remain available. Existing
accounts retain their previous admission policy, and existing Git, CLI and MCP
credentials are not revoked or challenged. Confirmation resends retain the existing
native limit of five per day.

Keep secrets in the existing environment secret stores and release secret, never in
source or reports. Upload the matching secret with each environment's standard
deployment. Deploy and validate dev first, then use the normal release PR and Ship
gate for production. Do not enable the policy with a missing widget or secret.

Targeted workerd tests simulate Siteverify but exercise the real native authorities.
They do not establish live challenge acceptance. Before promotion, verify real dev
signup, fresh-proof retry, concurrent/replayed proof refusal, email activation,
ordinary sign-in, and authenticated client access. Confirm the page at desktop and
375px widths in light and dark themes, including loading, failure and keyboard use.
