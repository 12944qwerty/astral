# Linked roles

The `astral-linked-roles` worker (`packages/linked-roles`) gives Discord's linked roles their GitHub data. A member links Discord and GitHub once; the worker reads their merged pull requests in `astral-app/astral` and reports two values:

- `addon_developer`: every merged change is under `packages/addons/` or `packages/catalog/`.
- `contributor`: at least one merged change is outside those folders.

A cron run every 15 minutes registers the metadata and refreshes 8 linked members, so roles follow new merges by themselves.

## Setup

1. Discord developer portal, the astral application:
   - OAuth2 redirect: `https://astral-roles.dylib.dev/discord/callback`
   - General Information, Linked Roles Verification URL: `https://astral-roles.dylib.dev/linked-roles`
2. GitHub, a new OAuth app with the callback URL `https://astral-roles.dylib.dev/github/callback`.
3. Secrets, from `packages/linked-roles`:

   ```bash
   for name in DISCORD_CLIENT_ID DISCORD_CLIENT_SECRET DISCORD_BOT_TOKEN GITHUB_CLIENT_ID GITHUB_CLIENT_SECRET; do bunx wrangler secret put "$name"; done
   ```

4. Server Settings, Roles: on Addon Developer and Contributor, Links, add the astral app with its matching requirement.

Deploy with `bunx wrangler deploy` from `packages/linked-roles`.
