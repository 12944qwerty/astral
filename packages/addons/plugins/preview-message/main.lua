local t = astral.i18n.t
local markdown = require("lib.markdown")
local emoji = require("lib.emoji")

local CDN = "https://cdn.discordapp.com"
local DEFAULT_AVATARS = 6
local COMPOSER_ICON = 0xFFABACB2
local EMPTY_CHECK_MS = 500
local MEDIA_LIMIT = 10

local current_user
local composing = false
local open_sheet

local function avatar_url(user)
	if type(user.avatar) == "string" and user.avatar != "" then
		return string.format("%s/avatars/%s/%s.webp?size=80", CDN, user.id, user.avatar)
	end
	local number = math.tointeger(tonumber(user.id)) or 0
	return string.format("%s/embed/avatars/%d.png", CDN, (number >> 22) % DEFAULT_AVATARS)
end

local function avatar_decoration_url(user)
	local asset = user.avatar_decoration_data and user.avatar_decoration_data.asset
	if type(asset) != "string" or not asset:match("^[%w_%-]+$") then
		return nil
	end
	return string.format("%s/avatar-decoration-presets/%s.png?size=96&passthrough=true", CDN, asset)
end

local function guild_author(channel, id)
	local guild_id = channel and astral.discord.channel_guild(channel)
	if not guild_id then
		return nil, nil
	end
	local guild = astral.discord.guild(guild_id)
	local member = guild and astral.discord.member(guild_id, id)
	return guild, member
end

local function guild_badge_url(primary_guild)
	local guild_id = primary_guild and primary_guild.identity_guild_id
	local badge = primary_guild and primary_guild.badge
	if
		type(guild_id) != "string"
		or not guild_id:match("^%d+$")
		or type(badge) != "string"
		or not badge:match("^[%w_%-]+$")
	then
		return nil
	end
	return string.format("%s/guild-tag-badges/%s/%s.png?size=32", CDN, guild_id, badge)
end

local function highest_role_color(guild, member)
	local roles = guild and guild.roles or {}
	local best_position, best_color = -1, nil
	for _, id in ipairs(member and member.roles or {}) do
		local role = roles[id]
		local color = role and tonumber(role.colors and role.colors.primary_color) or 0
		if color == 0 and role then
			color = tonumber(role.color) or 0
		end
		local position = role and tonumber(role.position) or -1
		if color > 0 and position > best_position then
			best_position, best_color = position, color
		end
	end
	return best_color
end

local function media_items(text)
	local items = {}
	local found = {}
	for match in text:gmatch("https://[^%s<>]+") do
		local address = match:gsub("[,%.%!%?;:]+$", "")
		local path = address:match("^https://[^/?#]+([^?#]*)") or ""
		local filename = path:match("([^/]+)$")
		local extension = path:match("%.([%w]+)$")
		extension = extension and extension:lower()
		local kind
		if
			extension == "gif"
			or extension == "png"
			or extension == "jpg"
			or extension == "jpeg"
			or extension == "webp"
			or extension == "avif"
		then
			kind = astral.SheetItemType.Image
		elseif extension == "mp4" or extension == "m4v" or extension == "mov" or extension == "webm" then
			kind = astral.SheetItemType.Video
		elseif path:find("/attachments/", 1, true) then
			kind = astral.SheetItemType.Attachment
		end
		if kind and not found[address] and #items < MEDIA_LIMIT then
			found[address] = true
			local item = { type = kind, url = address, filename = filename }
			if kind == astral.SheetItemType.Image or kind == astral.SheetItemType.Video then
				item.width = 240
				item.height = 160
				item.fit = "cover"
			end
			items[#items + 1] = item
		end
	end
	return items
end

local function preview_items(text, channel)
	local id = astral.discord.me() or current_user
	local user = id and astral.discord.user(id)
	local guild, member
	if id then
		guild, member = guild_author(channel, id)
	end
	local nickname = member and member.nick
	local name = nickname and nickname != "" and nickname or (user and (user.global_name or user.username)) or "You"
	local header =
		{ type = astral.SheetItemType.Text, text = name, bold = true, color = highest_role_color(guild, member) }
	local primary_guild = user and user.primary_guild
	local guild_tag_text, guild_badge
	if primary_guild and primary_guild.identity_enabled and type(primary_guild.tag) == "string" then
		guild_tag_text = primary_guild.tag
		guild_badge = guild_badge_url(primary_guild)
	end
	local runs = markdown.runs(text)
	for _, run in ipairs(emoji.runs(text, { guild_id = astral.discord.channel_guild(channel or "") })) do
		runs[#runs + 1] = run
	end
	return {
		{
			type = astral.SheetItemType.Message,
			author = {
				name = name,
				color = header.color,
				avatar_url = user and avatar_url(user),
				decoration_url = user and avatar_decoration_url(user),
				guild_tag = guild_tag_text,
				guild_badge_url = guild_badge,
			},
			content = text,
			runs = runs,
			attachments = media_items(text),
		},
	}
end

local function show_preview(channel)
	local text = astral.ui.composer_text()
	if text:match("^%s*$") then
		return
	end
	if open_sheet then
		open_sheet:close()
	end
	local ok, items = pcall(preview_items, text, channel)
	if not ok then
		astral.toasts.error(t("PREVIEW_FAILED", { reason = tostring(items) }))
		return
	end
	open_sheet = astral.ui.sheet(
		{ title = t("MESSAGE_PREVIEW"), items = items },
		function(action)
			if action == "closed" then
				open_sheet = nil
			end
		end
	)
end

astral.ui.composer(function(text)
	local now = not text:match("^%s*$")
	if now != composing then
		composing = now
		astral.time.after(0, astral.ui.refresh)
	end
	return {}
end)

local watching = false

local function watch_for_empty()
	if watching then
		return
	end
	watching = true
	astral.time.after(EMPTY_CHECK_MS, function()
		watching = false
		if astral.ui.composer_text():match("^%s*$") then
			composing = false
			astral.ui.refresh()
		else
			watch_for_empty()
		end
	end)
end

astral.ui.insert({ id = "composer.expressions", path = "^" }, function()
	if astral.ui.composer_text():match("^%s*$") then
		return nil
	end
	watch_for_empty()
	return {
		type = astral.InsertNodeType.View,
		row = true,
		justify = astral.Justify.Center,
		align = astral.Align.Center,
		width = 32,
		height = 32,
		radius = 8,
		action = "preview",
		label = t("PREVIEW_MESSAGE"),
		children = {
			{
				type = astral.InsertNodeType.Image,
				icon = "res://ic_mana_eye",
				width = 20,
				height = 20,
				color = COMPOSER_ICON,
			},
		},
	}
end, function(node)
	show_preview(node.channel_id)
end)

astral.events.on(astral.Event.Gateway, function(event)
	if type(event.data.user) == "table" then
		current_user = event.data.user.id
	end
	return nil
end, { "READY" })
