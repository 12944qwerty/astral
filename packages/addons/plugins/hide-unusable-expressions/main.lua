local t = astral.i18n.t

local USE_EXTERNAL_EMOJIS = 1 << 18
local USE_EXTERNAL_STICKERS = 1 << 37
local PREMIUM_ATTEMPTS = 12
local PREMIUM_RETRY_MS = 5000

local settings = astral.settings.section(t("EMOJIS"))
settings:switch("emojis", t("EMOJIS"), true, t("EMOJIS_SUBTITLE"))
settings:switch("stickers", t("STICKERS"), true, t("STICKERS_SUBTITLE"))

local function lookup(kind, id)
	local item
	if kind == "emojis" then
		item = astral.discord.emoji(id)
	else
		item = astral.discord.sticker(id)
	end
	if not item or not item.guild_id then
		return nil
	end
	return { guild = item.guild_id, animated = item.animated, available = item.available != false }
end

local premium

local function load_premium(attempt)
	astral.discord.request({ path = "/users/@me" }, function(response)
		local ok, user = pcall(astral.json.decode, response and response.ok and response.body or "")
		if ok and type(user) == "table" then
			premium = (math.tointeger(user.premium_type) or 0) > 0
			astral.ui.refresh()
		elseif attempt < PREMIUM_ATTEMPTS then
			astral.time.after(PREMIUM_RETRY_MS, function()
				load_premium(attempt + 1)
			end)
		end
	end)
end

local function has_nitro()
	return premium == true
end

local function may_use_external(guild, channel_id, permission)
	local me = astral.discord.me()
	local permissions = me and astral.discord.permissions(guild, me, channel_id)
	return not permissions or (permissions & permission) != 0
end

local function usable(item, kind, channel_id, permission)
	if not item.available then
		return false
	end
	local guild = channel_id and astral.discord.channel_guild(channel_id)
	if item.guild == guild then
		return kind != "emojis" or not item.animated or has_nitro()
	end
	if not has_nitro() then
		return false
	end
	return not guild or may_use_external(guild, channel_id, permission)
end

local function hide_unless(kind, setting, permission)
	return function(node)
		if not astral.settings.values[setting] or premium == nil then
			return nil
		end
		local item = lookup(kind, node.key)
		if not item or usable(item, kind, node.channel_id, permission) then
			return nil
		end
		return { hidden = true }
	end
end

astral.ui.patch({ id = "expression.emoji:custom:" }, hide_unless("emojis", "emojis", USE_EXTERNAL_EMOJIS))
astral.ui.patch({ id = "expression.sticker:" }, hide_unless("stickers", "stickers", USE_EXTERNAL_STICKERS))

for _, key in ipairs({ "emojis", "stickers" }) do
	astral.settings.on_change(key, function()
		astral.ui.refresh()
	end)
end

load_premium(1)
