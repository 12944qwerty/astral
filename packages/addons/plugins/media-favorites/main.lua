local t = astral.i18n.t

local SETTINGS_PATH = "/users/@me/settings-proto/2"
local FAVORITE_GIFS_FIELD = 2
local GIFS_FIELD = 1
local FORMAT_IMAGE, FORMAT_VIDEO = 1, 2
local BUTTON_BACKGROUND = 0x8F000000
local BUTTON_PADDING = 10
local BUTTON_GAP = 8
local ICON_SIZE = 24

local media = {}
local loading = {}

local function varint(value)
	local bytes = {}
	repeat
		local byte = value & 0x7F
		value = value >> 7
		bytes[#bytes + 1] = string.char(value > 0 and (byte | 0x80) or byte)
	until value == 0
	return table.concat(bytes)
end

local function tag(field, wire)
	return varint((field << 3) | wire)
end

local function field_varint(field, value)
	return tag(field, 0) .. varint(value)
end

local function field_bytes(field, value)
	return tag(field, 2) .. varint(#value) .. value
end

local function favorite_entry(item, order)
	local favorite = field_varint(1, item.format)
		.. field_bytes(2, item.src)
		.. field_varint(3, item.width)
		.. field_varint(4, item.height)
		.. field_varint(5, order)
	local entry = field_bytes(1, item.url) .. field_bytes(2, favorite)
	return field_bytes(FAVORITE_GIFS_FIELD, field_bytes(GIFS_FIELD, entry))
end

local function is_gif(kind, url)
	return kind == "image/gif" or kind == "gifv" or (type(url) == "string" and url:lower():match("%.gif[%?]?") ~= nil)
end

local function item_of(url, src, width, height, video)
	if type(url) ~= "string" or url == "" then
		return nil
	end
	return {
		url = url,
		src = type(src) == "string" and src ~= "" and src or url,
		width = math.tointeger(width) or 0,
		height = math.tointeger(height) or 0,
		format = video and FORMAT_VIDEO or FORMAT_IMAGE,
	}
end

local function first_media(message)
	for _, attachment in ipairs(type(message.attachments) == "table" and message.attachments or {}) do
		local kind = type(attachment.content_type) == "string" and attachment.content_type or ""
		if kind:sub(1, 6) == "image/" or kind:sub(1, 6) == "video/" then
			if is_gif(kind, attachment.url) then
				return false
			end
			return item_of(
				attachment.url,
				attachment.proxy_url,
				attachment.width,
				attachment.height,
				kind:sub(1, 6) == "video/"
			)
		end
	end
	for _, embed in ipairs(type(message.embeds) == "table" and message.embeds or {}) do
		if embed.type == "gifv" then
			return false
		end
		local video, image = embed.video, embed.image or embed.thumbnail
		if type(video) == "table" and video.url then
			return item_of(video.url, video.proxy_url, video.width, video.height, true)
		end
		if type(image) == "table" and image.url then
			if is_gif(nil, image.url) then
				return false
			end
			return item_of(image.url, image.proxy_url, image.width, image.height, false)
		end
	end
	return false
end

local function load(target)
	local key = target.message_id
	loading[key] = true
	astral.discord.request({
		path = "/channels/" .. target.channel_id .. "/messages?around=" .. key .. "&limit=1",
	}, function(response)
		loading[key] = nil
		local ok, messages = pcall(astral.json.decode, response and response.ok and response.body or "")
		local message = ok and type(messages) == "table" and messages[1] or nil
		media[key] = type(message) == "table" and message.id == key and first_media(message) or false
		astral.ui.refresh()
	end)
end

local function current()
	local target = astral.ui.last_message()
	if not target then
		return nil
	end
	local item = media[target.message_id]
	if item == nil and not loading[target.message_id] then
		load(target)
	end
	return item or nil
end

local function favorite(item)
	astral.discord.request({ path = SETTINGS_PATH }, function(response)
		local ok, body = pcall(astral.json.decode, response and response.ok and response.body or "")
		local existing = ok and type(body) == "table" and astral.base64.decode(body.settings or "") or nil
		if not existing then
			astral.toasts.error(t("FAILED"))
			return
		end
		local merged = existing .. favorite_entry(item, astral.time.now_ms() // 1000)
		astral.discord.request({
			method = "PATCH",
			path = SETTINGS_PATH,
			body = { settings = astral.base64.encode(merged) },
		}, function(saved)
			if saved and saved.ok then
				astral.toasts.success(t("ADDED"))
			else
				astral.toasts.error(t("FAILED"))
			end
		end)
	end)
end

astral.ui.insert({ id = "viewer-more", path = "^" }, function()
	if not current() then
		return nil
	end
	return {
		type = astral.InsertNodeType.View,
		row = true,
		position = astral.InsertPosition.Start,
		padding = BUTTON_PADDING,
		margin = { 0, 0, BUTTON_GAP, 0 },
		background = BUTTON_BACKGROUND,
		radius = ICON_SIZE / 2 + BUTTON_PADDING,
		action = "favorite",
		text = t("FAVORITE"),
		children = {
			{
				type = astral.InsertNodeType.Image,
				icon = "res://ic_mana_star",
				width = ICON_SIZE,
				height = ICON_SIZE,
				color = 0xFFFFFFFF,
			},
		},
	}
end, function()
	local item = current()
	if item then
		favorite(item)
	end
end)
