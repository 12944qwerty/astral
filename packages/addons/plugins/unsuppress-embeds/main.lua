local SUPPRESS_EMBEDS = 1 << 2

local function t(key, variables)
	local text = astral.i18n.t(key)
	for name, value in pairs(variables or {}) do
		text = text:gsub("{" .. name .. "}", function()
			return value
		end)
	end
	return text
end

local function suppressed(message)
	return (message.flags or 0) & SUPPRESS_EMBEDS ~= 0
end

local function may_change_flags(node, message)
	local me = astral.discord.me()
	local private = node.guild_id == nil
	if me and message.author and message.author.id == me then
		if private then
			return true
		end
		local granted = astral.discord.permissions(node.guild_id, me, node.channel_id)
		return astral.permissions.any(granted, astral.Permission.EMBED_LINKS, astral.Permission.ADMINISTRATOR)
	end
	if private or not me then
		return false
	end
	local granted = astral.discord.permissions(node.guild_id, me, node.channel_id)
	return astral.permissions.any(granted, astral.Permission.MANAGE_MESSAGES, astral.Permission.ADMINISTRATOR)
end

local function failure_reason(response)
	local ok, body = pcall(astral.json.decode, response.body or "")
	if ok and type(body) == "table" and type(body.message) == "string" then
		return body.message
	end
	return response.error or t("CHANGE_REFUSED")
end

local label = t("UNSUPPRESS_EMBEDS")

local function restore(node)
	local message = node:message()
	if not message or not suppressed(message) or not may_change_flags(node, message) then
		return
	end
	astral.discord.request({
		method = "PATCH",
		path = "/channels/" .. node.channel_id .. "/messages/" .. node.message_id,
		body = { flags = message.flags & ~SUPPRESS_EMBEDS },
	}, function(response)
		if not response.ok then
			astral.ui.toast(label, t("CHANGE_FAILED", { action = label, reason = failure_reason(response) }))
		end
	end)
end

astral.ui.message_action(label, restore, {
	icon = "res://ic_mana_eye",
	when = function(node)
		local message = node:message()
		return message ~= nil and suppressed(message) and may_change_flags(node, message)
	end,
})
