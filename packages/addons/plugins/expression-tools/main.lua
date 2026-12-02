local function t(key, values)
	local text = astral.i18n.t(key)
	for name, value in pairs(values or {}) do
		text = text:gsub("{" .. name .. "}", function()
			return value
		end)
	end
	return text
end

local EMOJI_CDN = "https://cdn.discordapp.com/emojis/"
local MENU = "Copy Emoji Image Link^"
local ROW_BACKGROUND = 0x1497979F
local DIVIDER = 0x1F97979F
local DIVIDER_INSET = 55
local FOREGROUND = 0xFFFBFBFB
local ADMINISTRATOR = 8
local MANAGE_EXPRESSIONS = 1073741824
local UPLOAD_DELAY_MS = 1400
local DISMISS_DELAY_MS = 450

local current

local function emoji_from_url(key)
	local id = key:match("^(%d+)%.")
	if not id or not key:find("size=160", 1, true) then
		return nil
	end
	return { id = id }
end

local function describe(emoji)
	local found = astral.discord.emoji(emoji.id)
	if not found then
		return nil
	end
	return { id = emoji.id, name = found.name, animated = found.animated == true }
end

local function markup(emoji)
	return string.format("<%s:%s:%s>", emoji.animated and "a" or "", emoji.name, emoji.id)
end

local function divider()
	return {
		type = astral.InsertNodeType.View,
		background = ROW_BACKGROUND,
		padding = { DIVIDER_INSET, 0, 0, 0 },
		fill = true,
		children = { { type = astral.InsertNodeType.View, background = DIVIDER, height = 0.5, fill = true } },
	}
end

local function menu_row(label, icon, action)
	return {
		type = astral.InsertNodeType.View,
		background = ROW_BACKGROUND,
		row = true,
		padding = 12,
		fill = true,
		action = action,
		children = {
			{
				type = astral.InsertNodeType.Image,
				icon = icon,
				width = 24,
				height = 24,
				margin = { 4, 4, 16, 4 },
				color = FOREGROUND,
			},
			{ type = astral.InsertNodeType.Text, text = label, size = 16, weight = 500, color = FOREGROUND },
		},
	}
end

local function can_manage(guild, me)
	local granted = astral.discord.permissions(guild.id, me)
	return granted ~= nil and (granted & (ADMINISTRATOR | MANAGE_EXPRESSIONS)) ~= 0
end

local function managed_guilds()
	local me = astral.discord.me()
	local list = {}
	for _, guild in ipairs(me and astral.discord.guilds() or {}) do
		if can_manage(guild, me) then
			list[#list + 1] = guild
		end
	end
	table.sort(list, function(a, b)
		return a.name:lower() < b.name:lower()
	end)
	return list
end

local function upload(emoji, guild)
	local extension = emoji.animated and "gif" or "png"
	local url = string.format("%s%s.%s?size=128&quality=lossless", EMOJI_CDN, emoji.id, extension)
	astral.net.request({ url = url, timeout_ms = 15000 }, function(response)
		local bytes = response
			and response.status == 200
			and response.body_base64
			and astral.base64.decode(response.body_base64)
		if not bytes or bytes == "" then
			astral.ui.toast(t("EXPRESSION_TOOLS"), t("COULD_NOT_FETCH", { name = emoji.name }))
			return
		end
		if not astral.media.offer_pick(bytes, emoji.name .. "." .. extension) then
			astral.ui.toast(t("EXPRESSION_TOOLS"), t("COULD_NOT_FETCH", { name = emoji.name }))
			return
		end
		astral.ui.dismiss()
		astral.time.after(DISMISS_DELAY_MS, function()
			astral.ui.open("discord://-/guilds/" .. guild.id .. "/settings/emoji")
		end)
		astral.ui.toast(t("EXPRESSION_TOOLS"), t("CLONING", { name = emoji.name, guild = guild.name }))
		astral.time.after(UPLOAD_DELAY_MS, function()
			astral.ui.press("Upload Emoji")
		end)
	end)
end

local function clone_sheet(emoji)
	local guilds = managed_guilds()
	local items = {
		{ type = astral.SheetItemType.Heading, text = t("YOUR_SERVERS") },
	}
	if #guilds == 0 then
		items[#items + 1] = { type = astral.SheetItemType.Text, text = t("NO_OWNED_SERVERS") }
	end
	local by_action = {}
	for index, guild in ipairs(guilds) do
		local action = "guild:" .. index
		by_action[action] = guild
		items[#items + 1] = {
			type = astral.SheetItemType.Row,
			action = action,
			items = { { type = astral.SheetItemType.Text, text = guild.name } },
		}
	end
	local sheet
	sheet = astral.ui.sheet({ title = t("CLONE_TO_SERVER"), items = items, expanded = true }, function(action)
		local guild = by_action[action]
		if guild then
			sheet:close()
			upload(emoji, guild)
		end
	end)
end

astral.ui.insert("image:" .. EMOJI_CDN, function(node)
	local emoji = emoji_from_url(node.key)
	if emoji then
		current = emoji
	end
	return nil
end)

astral.ui.patch("Copy Emoji Image Link", function()
	return current and { radius = 0 } or nil
end)

astral.ui.insert(MENU, function()
	if not current then
		return nil
	end
	return {
		divider(),
		menu_row(t("COPY_MARKUP"), "res://ic_mana_copy", "markup"),
		divider(),
		menu_row(t("CLONE"), "res://ic_mana_circle_plus", "clone"),
	}
end, function(_, action)
	local emoji = current and describe(current)
	if not emoji then
		astral.ui.toast(t("EXPRESSION_TOOLS"), t("UNKNOWN_EMOJI"))
		return
	end
	if action == "markup" then
		local copied = astral.ui.copy(markup(emoji))
		astral.ui.toast(t("EXPRESSION_TOOLS"), copied == false and t("COULD_NOT_COPY") or t("MARKUP_COPIED"))
	elseif action == "clone" then
		clone_sheet(emoji)
	end
end)

local FRECENCY = "/users/@me/settings-proto/2"
local FAVORITE_STICKERS = 3
local STICKER_IDS = 1
local LENGTH_DELIMITED, FIXED64 = 2, 1
local STICKER_ANCHOR = "sticker-view-more^"
local BUTTON_BACKGROUND = 0x1F97979F

local favorites
local loading = false
local sticker_names = {}

local function read_varint(bytes, at)
	local value, shift = 0, 0
	repeat
		local byte = bytes:byte(at)
		if not byte or shift > 63 then
			return nil, at
		end
		value = value | ((byte & 0x7F) << shift)
		shift = shift + 7
		at = at + 1
	until byte < 0x80
	return value, at
end

local function write_varint(value)
	local out = {}
	repeat
		local byte = value & 0x7F
		value = value >> 7
		out[#out + 1] = string.char(value > 0 and (byte | 0x80) or byte)
	until value == 0
	return table.concat(out)
end

local function skip_value(bytes, at, wire)
	if wire == 0 then
		local _, next_at = read_varint(bytes, at)
		return next_at
	elseif wire == FIXED64 then
		return at + 8
	elseif wire == LENGTH_DELIMITED then
		local length, next_at = read_varint(bytes, at)
		return length and next_at + length or nil
	elseif wire == 5 then
		return at + 4
	end
	return nil
end

local function each_field(bytes, visit)
	local at = 1
	while at <= #bytes do
		local key, value_at = read_varint(bytes, at)
		if not key then
			return false
		end
		local finish = skip_value(bytes, value_at, key & 7)
		if not finish or finish > #bytes + 1 then
			return false
		end
		visit(key >> 3, key & 7, at, value_at, finish)
		at = finish
	end
	return true
end

local function payload_of(bytes, value_at)
	local length, start = read_varint(bytes, value_at)
	return bytes:sub(start, start + length - 1)
end

local function decode_sticker_ids(payload)
	local ids = {}
	each_field(payload, function(number, wire, _, value_at, finish)
		if number ~= STICKER_IDS then
			return
		end
		local packed = wire == LENGTH_DELIMITED and payload_of(payload, value_at)
			or wire == FIXED64 and payload:sub(value_at, finish - 1)
			or ""
		for offset = 1, #packed - 7, 8 do
			ids[#ids + 1] = tostring(string.unpack("<i8", packed, offset))
		end
	end)
	return ids
end

local function favorite_ids(settings)
	local ids = {}
	each_field(settings, function(number, wire, _, value_at)
		if number == FAVORITE_STICKERS and wire == LENGTH_DELIMITED then
			for _, id in ipairs(decode_sticker_ids(payload_of(settings, value_at))) do
				ids[#ids + 1] = id
			end
		end
	end)
	return ids
end

local function length_delimited(number, payload)
	return write_varint((number << 3) | LENGTH_DELIMITED) .. write_varint(#payload) .. payload
end

local function with_favorites(settings, ids)
	local kept = {}
	local complete = each_field(settings, function(number, _, start, _, finish)
		if number ~= FAVORITE_STICKERS then
			kept[#kept + 1] = settings:sub(start, finish - 1)
		end
	end)
	if not complete then
		return nil
	end
	local packed = {}
	for _, id in ipairs(ids) do
		local number = math.tointeger(tonumber(id))
		if number then
			packed[#packed + 1] = string.pack("<i8", number)
		end
	end
	kept[#kept + 1] = length_delimited(FAVORITE_STICKERS, length_delimited(STICKER_IDS, table.concat(packed)))
	return table.concat(kept)
end

local function load_settings(done)
	astral.discord.request({ method = "GET", path = FRECENCY }, function(response)
		local ok, body = pcall(astral.json.decode, response.body or "")
		local settings = response.ok and ok and type(body) == "table" and astral.base64.decode(body.settings or "")
		done(settings or nil)
	end)
end

local function refresh_favorites()
	if loading then
		return
	end
	loading = true
	load_settings(function(settings)
		loading = false
		if settings then
			favorites = favorite_ids(settings)
			astral.ui.refresh()
		end
	end)
end

local function contains(ids, sticker)
	for _, id in ipairs(ids) do
		if id == sticker then
			return true
		end
	end
	return false
end

local function is_favorite(sticker)
	return contains(favorites or {}, sticker)
end

local function sticker_name(sticker)
	if sticker_names[sticker] == nil then
		sticker_names[sticker] = false
		astral.discord.request({ method = "GET", path = "/stickers/" .. sticker }, function(response)
			local ok, body = pcall(astral.json.decode, response.body or "")
			if response.ok and ok and type(body) == "table" and type(body.name) == "string" then
				sticker_names[sticker] = body.name
			end
		end)
	end
	return sticker_names[sticker] or sticker
end

local function pressed_sticker()
	local pressed = astral.ui.last_press()
	return pressed and pressed:match("^message%.sticker:(%d+)$") or nil
end

local function toggle_favorite(sticker)
	local name = sticker_name(sticker)
	load_settings(function(settings)
		local ids = settings and favorite_ids(settings)
		if not ids then
			astral.ui.toast(t("EXPRESSION_TOOLS"), t("FAVORITES_UNAVAILABLE"))
			return
		end
		local adding = not contains(ids, sticker)
		local updated = adding and { sticker } or {}
		for _, id in ipairs(ids) do
			if id ~= sticker then
				updated[#updated + 1] = id
			end
		end
		local rewritten = with_favorites(settings, updated)
		if not rewritten then
			astral.ui.toast(t("EXPRESSION_TOOLS"), t("FAVORITES_UNAVAILABLE"))
			return
		end
		local body = { settings = astral.base64.encode(rewritten) }
		astral.discord.request({ method = "PATCH", path = FRECENCY, body = body }, function(response)
			if not response.ok then
				astral.log("Failed to update favorite sticker " .. sticker .. ": HTTP " .. tostring(response.status))
				astral.ui.toast(t("EXPRESSION_TOOLS"), t("FAVORITES_UNAVAILABLE"))
				return
			end
			favorites = updated
			local key = adding and "ADDED_TO_FAVORITES" or "REMOVED_FROM_FAVORITES"
			astral.ui.toast(t("EXPRESSION_TOOLS"), t(key, { name = name }))
			astral.ui.refresh()
		end)
	end)
end

astral.ui.insert(STICKER_ANCHOR, function()
	local sticker = pressed_sticker()
	if not sticker then
		return nil
	end
	sticker_name(sticker)
	if favorites == nil then
		refresh_favorites()
	end
	return {
		type = astral.InsertNodeType.View,
		row = true,
		align = astral.Align.Center,
		background = BUTTON_BACKGROUND,
		radius = 8,
		padding = { 21, 10, 21, 10 },
		margin = { 0, 0, 0, 8 },
		fill = true,
		justify = astral.Justify.Center,
		action = "favorite",
		children = {
			{
				type = astral.InsertNodeType.Text,
				text = is_favorite(sticker) and t("UNFAVORITE") or t("FAVORITE"),
				size = 14,
				weight = 600,
				color = FOREGROUND,
			},
		},
		position = astral.InsertPosition.Start,
	}
end, function(_, action)
	local sticker = action == "favorite" and pressed_sticker()
	if sticker then
		toggle_favorite(sticker)
	end
end)
