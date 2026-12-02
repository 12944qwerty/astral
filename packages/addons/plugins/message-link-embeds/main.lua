local MAXIMUM_EMBEDS = 3
local SNIPPET = 600
local SURFACE = 0xFF2B2D31
local NAME = 0xFFF2F3F5
local TEXT = 0xFFDBDEE1
local MUTED = 0xFF949BA4
local AVATAR = 40
local IMAGE_WIDTH = 240
local IMAGE_HEIGHT = 240
local CDN = "https://cdn.discordapp.com/"
local TAG_SURFACE = 0xFF3F4147
local APP_TAG = 0xFF5865F2
local MAXIMUM_MEDIA = 4
local IMAGE_EMBED, GIFV_EMBED = "image", "gifv"
local LOTTIE_STICKER, GIF_STICKER = 3, 4
local STICKER_SIZE = 160
local MAXIMUM_FETCHED = 200
local FILE_SURFACE = 0xFF1E1F22

local t = astral.i18n.t

local function links_in(content)
	local links = {}
	for guild, channel, message in tostring(content or ""):gmatch("discord%.com/channels/([%d@me]+)/(%d+)/(%d+)") do
		links[#links + 1] = { guild = guild, channel = channel, message = message }
		if #links == MAXIMUM_EMBEDS then
			break
		end
	end
	return links
end

local function author_name(message)
	local author = message.author or {}
	return author.global_name or author.username or "Unknown"
end

local function avatar_url(author)
	if type(author.avatar) == "string" and author.avatar ~= "" then
		return string.format("%savatars/%s/%s.png?size=80", CDN, author.id, author.avatar)
	end
	local index = author.id and (tonumber(author.id:sub(-6)) or 0) % 6 or 0
	return string.format("%sembed/avatars/%d.png", CDN, index)
end

local function readable(content)
	return (
		tostring(content or ""):gsub("<@!?(%d+)>", function(id)
			local user = astral.discord.user(id)
			return "@" .. (user and (user.global_name or user.username) or id)
		end)
	)
end

local function body(content)
	local text = readable(content)
	if #text <= SNIPPET then
		return text
	end
	local cut = text:sub(1, SNIPPET)
	local open = cut:match(".*()<a?:[%w_]*:?%d*$")
	if open then
		cut = cut:sub(1, open - 1)
	end
	while #cut > 0 and cut:byte(#cut) >= 0x80 and cut:byte(#cut) < 0xC0 do
		cut = cut:sub(1, -2)
	end
	if #cut > 0 and cut:byte(#cut) >= 0xC0 then
		cut = cut:sub(1, -2)
	end
	return cut .. "…"
end

local function role_color(guild_id, user_id)
	if not guild_id or guild_id == "@me" or not user_id then
		return NAME
	end
	local guild = astral.discord.guild(guild_id)
	local member = guild and astral.discord.member(guild_id, user_id)
	if not guild or not member then
		return NAME
	end
	local best, color = -1, NAME
	for _, role_id in ipairs(member.roles or {}) do
		local role = guild.roles[role_id]
		local value = role and role.colors and tonumber(role.colors.primary_color) or 0
		local position = role and tonumber(role.position) or -1
		if value ~= 0 and position > best then
			best, color = position, 0xFF000000 + value
		end
	end
	return color
end

local function guild_tag(author)
	local tag = type(author.primary_guild) == "table" and author.primary_guild or nil
	if not tag or tag.identity_enabled == false or type(tag.tag) ~= "string" or tag.tag == "" then
		return nil
	end
	local children = {}
	if type(tag.badge) == "string" and type(tag.identity_guild_id) == "string" then
		children[1] = {
			type = astral.InsertNodeType.Image,
			icon = string.format("%sguild-tag-badges/%s/%s.png?size=32", CDN, tag.identity_guild_id, tag.badge),
			width = 12,
			height = 12,
			margin = { 0, 0, 3, 0 },
		}
	end
	children[#children + 1] =
		{ type = astral.InsertNodeType.Text, text = tag.tag, size = 12, weight = 600, color = NAME }
	return {
		type = astral.InsertNodeType.View,
		row = true,
		align = astral.Align.Center,
		background = TAG_SURFACE,
		radius = 4,
		padding = { 4, 1, 4, 1 },
		margin = { 6, 0, 0, 0 },
		children = children,
	}
end

local function app_tag(author)
	if not author.bot then
		return nil
	end
	return {
		type = astral.InsertNodeType.View,
		background = APP_TAG,
		radius = 4,
		padding = { 4, 1, 4, 1 },
		margin = { 6, 0, 0, 0 },
		children = { { type = astral.InsertNodeType.Text, text = t("APP"), size = 11, weight = 600, color = NAME } },
	}
end

local function timestamp(message)
	return astral.time.iso(astral.snowflake.timestamp(message.id), { local_time = true })
end

local function scaled(width, height)
	width, height = tonumber(width) or IMAGE_WIDTH, tonumber(height) or IMAGE_HEIGHT
	local scale = math.min(1, IMAGE_WIDTH / math.max(width, 1), IMAGE_HEIGHT / math.max(height, 1))
	return math.floor(width * scale), math.floor(height * scale)
end

local function image_node(attachment)
	local width, height = scaled(attachment.width, attachment.height)
	return {
		type = astral.InsertNodeType.Image,
		icon = attachment.proxy_url or attachment.url,
		width = width,
		height = height,
		radius = 8,
		animated = true,
		margin = { 0, 6, 0, 0 },
	}
end

local function video_node(uri, width, height)
	width, height = scaled(width, height)
	return {
		type = astral.InsertNodeType.Player,
		uri = uri,
		muted = true,
		width = width,
		height = height,
		radius = 8,
		margin = { 0, 6, 0, 0 },
	}
end

local function file_node(attachment)
	return {
		type = astral.InsertNodeType.View,
		background = FILE_SURFACE,
		radius = 8,
		padding = { 10, 8, 10, 8 },
		margin = { 0, 6, 0, 0 },
		children = {
			{ type = astral.InsertNodeType.Text, text = tostring(attachment.filename or ""), size = 14, color = TEXT },
		},
	}
end

local function attachment_node(attachment)
	if type(attachment.url) ~= "string" then
		return nil
	end
	local kind = tostring(attachment.content_type or "")
	if kind:sub(1, 6) == "image/" then
		return image_node(attachment)
	end
	if kind:sub(1, 6) == "video/" then
		return video_node(attachment.proxy_url or attachment.url, attachment.width, attachment.height)
	end
	return file_node(attachment)
end

local function gifv_node(embed)
	local video = type(embed.video) == "table" and embed.video or nil
	if embed.type ~= GIFV_EMBED or not video or type(video.proxy_url or video.url) ~= "string" then
		return nil
	end
	return video_node(video.proxy_url or video.url, video.width, video.height)
end

local function embed_image_node(embed)
	local image = type(embed.thumbnail) == "table" and embed.thumbnail or nil
	if embed.type ~= IMAGE_EMBED or not image or type(image.proxy_url or image.url) ~= "string" then
		return nil
	end
	return image_node({ proxy_url = image.proxy_url, url = image.url, width = image.width, height = image.height })
end

local function embed_node(embed)
	if type(embed) ~= "table" then
		return nil
	end
	return gifv_node(embed) or embed_image_node(embed)
end

local function sticker_node(sticker)
	if type(sticker) ~= "table" or not tostring(sticker.id or ""):match("^%d+$") then
		return nil
	end
	local format = tonumber(sticker.format_type)
	if format == LOTTIE_STICKER then
		return {
			type = astral.InsertNodeType.Lottie,
			uri = string.format("%sstickers/%s.json", CDN, sticker.id),
			width = STICKER_SIZE,
			height = STICKER_SIZE,
			margin = { 0, 6, 0, 0 },
		}
	end
	local extension = format == GIF_STICKER and "gif" or "png"
	return {
		type = astral.InsertNodeType.Image,
		icon = string.format(
			"https://media.discordapp.net/stickers/%s.%s?size=%d",
			sticker.id,
			extension,
			STICKER_SIZE
		),
		width = STICKER_SIZE,
		height = STICKER_SIZE,
		animated = true,
		margin = { 0, 6, 0, 0 },
	}
end

local function media_nodes(message)
	local nodes = {}
	for _, sticker in ipairs(message.sticker_items or {}) do
		nodes[#nodes + 1] = sticker_node(sticker)
	end
	for _, attachment in ipairs(message.attachments or {}) do
		nodes[#nodes + 1] = attachment_node(attachment)
	end
	for _, embed in ipairs(message.embeds or {}) do
		nodes[#nodes + 1] = embed_node(embed)
	end
	return { table.unpack(nodes, 1, math.min(#nodes, MAXIMUM_MEDIA)) }
end

local function header(link, linked, author)
	local children = {
		{
			type = astral.InsertNodeType.Text,
			text = author_name(linked),
			size = 16,
			weight = 600,
			color = role_color(link.guild, author.id),
		},
	}
	children[#children + 1] = app_tag(author)
	children[#children + 1] = guild_tag(author)
	children[#children + 1] = {
		type = astral.InsertNodeType.Text,
		text = timestamp(linked),
		size = 12,
		color = MUTED,
		margin = { 6, 0, 0, 0 },
	}
	return { type = astral.InsertNodeType.View, row = true, align = astral.Align.Center, children = children }
end

local fetched, fetching, fetched_count = {}, {}, 0

local function remember(key, message)
	if fetched_count >= MAXIMUM_FETCHED then
		fetched, fetched_count = {}, 0
	end
	fetched[key] = message
	fetched_count = fetched_count + 1
end

local function fetch(link, key)
	fetching[key] = true
	local path = string.format("/channels/%s/messages?around=%s&limit=1", link.channel, link.message)
	astral.discord.request({ method = "GET", path = path }, function(response)
		if not response.ok then
			return
		end
		local ok, list = pcall(astral.json.decode, response.body)
		local found = ok and type(list) == "table" and list[1] or nil
		if type(found) == "table" and found.id == link.message then
			remember(key, found)
			astral.ui.refresh()
		end
	end)
end

local function linked_message(link)
	local key = link.channel .. ":" .. link.message
	local linked = astral.discord.raw_message(link.channel, link.message) or fetched[key]
	if type(linked) == "table" then
		return linked
	end
	if not fetching[key] then
		fetch(link, key)
	end
	return nil
end

local function card(link)
	local linked = linked_message(link)
	if type(linked) ~= "table" then
		return nil
	end
	linked.id = linked.id or link.message
	local author = type(linked.author) == "table" and linked.author or {}
	local column = {
		type = astral.InsertNodeType.View,
		children = { header(link, linked, author) },
	}
	local text = body(linked.content)
	if text ~= "" then
		column.children[#column.children + 1] =
			{ type = astral.InsertNodeType.Text, text = text, size = 16, color = TEXT, fill = true }
	end
	for _, media in ipairs(media_nodes(linked)) do
		column.children[#column.children + 1] = media
	end
	return {
		type = astral.InsertNodeType.View,
		row = true,
		align = astral.Align.Start,
		background = SURFACE,
		radius = 8,
		padding = { 12, 10, 12, 10 },
		margin = { 0, 6, 0, 0 },
		fill = true,
		action = link.channel .. ":" .. link.message,
		children = {
			{
				type = astral.InsertNodeType.Image,
				icon = avatar_url(author),
				width = AVATAR,
				height = AVATAR,
				radius = AVATAR / 2,
				margin = { 0, 2, 12, 0 },
			},
			column,
		},
	}
end

local RETRY_MS = 500
local RETRIES = 6
local retries = {}
local refresh_pending = false

local function retry_later(message_id)
	local count = retries[message_id] or 0
	if count >= RETRIES then
		return
	end
	retries[message_id] = count + 1
	if refresh_pending then
		return
	end
	refresh_pending = true
	astral.time.after(RETRY_MS, function()
		refresh_pending = false
		astral.ui.refresh()
	end)
end

astral.ui.insert({ id = "message.content:" }, function(node)
	local message = node.message_id and node.channel_id and astral.discord.message(node.channel_id, node.message_id)
	if node.message_id and not message then
		retry_later(node.message_id)
		return nil
	end
	local cards = {}
	for _, link in ipairs(links_in(message and message.content)) do
		cards[#cards + 1] = card(link)
	end
	return #cards > 0 and cards or nil
end, function(_, action)
	local channel, message = action:match("^(%d+):(%d+)$")
	if channel then
		astral.ui.open_channel(channel, message)
	end
end)
