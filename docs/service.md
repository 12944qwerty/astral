# astral service

The `astral-api` worker (`packages/service`) at `https://astral-api.dylib.dev` backs the astral Discord application and the astral GitHub App.

## Linked roles

Linked roles get their GitHub data from it. A member links Discord and GitHub once; the worker reads their merged pull requests in `astral-app/astral` and their GitHub Sponsors sponsorship of the `astral-app` organization, and reports three values:

- `addon_developer`: every merged change is under `packages/addons/` or `packages/catalog/`.
- `contributor`: at least one merged change is outside those folders.
- `sponsor`: they sponsor the `astral-app` organization on GitHub Sponsors (the organization's Open Collective listing), publicly or privately.

A cron run every 15 minutes registers the metadata and refreshes 8 linked members, so roles follow new merges by themselves.

### Setup

1. Discord developer portal, the astral application (1578682798208852009):
   - OAuth2 redirect: `https://astral-api.dylib.dev/discord/callback`
   - General Information, Linked Roles Verification URL: `https://astral-api.dylib.dev/linked-roles`
2. The astral GitHub App in the astral-app organization, with user tokens that do not expire and the callback URL `https://astral-api.dylib.dev/github/callback`.
3. Secrets, from `packages/service`:

   ```bash
   for name in DISCORD_CLIENT_ID DISCORD_CLIENT_SECRET DISCORD_BOT_TOKEN GITHUB_CLIENT_ID GITHUB_CLIENT_SECRET; do bunx wrangler secret put "$name"; done
   ```

4. Server Settings, Roles: on Addon Developer, Contributor and Sponsor, Links, add the astral app with its matching requirement.

Deploy with `bunx wrangler deploy` from `packages/service`.
