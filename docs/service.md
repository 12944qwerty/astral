# astral service

The `astral-api` worker (`packages/service`) at `https://api.astral.llc` backs the astral Discord application and the astral GitHub App.

## Linked roles

Linked roles get their GitHub data from it. A member links Discord and GitHub once; the worker reads their merged pull requests in `astral-app/astral` and their GitHub Sponsors sponsorship of the `astral-app` organization, and reports four values:

- `addon_developer`: every merged change is under `packages/addons/` or `packages/catalog/`.
- `contributor`: at least one merged change is outside those folders.
- `sponsor`: they sponsor the `astral-app` organization on GitHub Sponsors (the organization's Open Collective listing), publicly or privately.
- `answers`: how many support questions they helped solve, for the Support role. It adds two counts:
  - threads in the `#support` forum opened by someone else where the opener reacted ✅ to one of their replies, or where the thread carries the `Solved` tag and they replied;
  - issues in `astral-app/astral` closed as completed that they commented on and did not open.

A cron run every 15 minutes scans up to 6 changed `#support` threads, registers the metadata and refreshes 8 linked members, so roles follow new merges and answers by themselves. Credits are kept per thread, so a ✅ taken back or a reply deleted drops the credit on the next scan.

### Setup

1. Discord developer portal, the astral application (1578682798208852009):
   - OAuth2 redirect: `https://api.astral.llc/discord/callback`
   - General Information, Linked Roles Verification URL: `https://api.astral.llc/linked-roles`
2. The astral GitHub App in the astral-app organization, with user tokens that do not expire and the callback URL `https://api.astral.llc/github/callback`.
3. Secrets, from `packages/service`:

   ```bash
   for name in DISCORD_CLIENT_ID DISCORD_CLIENT_SECRET DISCORD_BOT_TOKEN GITHUB_CLIENT_ID GITHUB_CLIENT_SECRET; do bunx wrangler secret put "$name"; done
   ```

4. Server Settings, Roles: on Addon Developer, Contributor and Sponsor, Links, add the astral app with its matching requirement. On Support, require Support answers of at least 3.
5. The `#support` forum gets a `Solved` tag for moderators and openers to close answered threads, and its guidelines tell openers to react ✅ to the reply that fixed it.

Deploy with `bunx wrangler deploy` from `packages/service`.
