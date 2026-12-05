local function t(key, values)
	local text = astral.i18n.t(key)
	for name, value in values or {} do
		text = text:gsub($"\{{name}}", || -> value)
	end
	return text
end

local EMOJI_CDN = "https://cdn.discordapp.com/emojis/"
local STICKER_CDN = "https://media.discordapp.net/stickers/"
local LOTTIE = 3
local GIF = 4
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
	return granted != nil and (granted & (ADMINISTRATOR | MANAGE_EXPRESSIONS)) != 0
end

local function managed_guilds()
	local me = astral.discord.me()
	local list = {}
	for _, guild in ipairs(me and astral.discord.guilds() or {}) do
		if can_manage(guild, me) then
			list[#list + 1] = guild
		end
	end
	table.sort(list, |a, b| -> a.name:lower() < b.name:lower())
	return list
end

local function emoji_extension(emoji)
	return emoji.animated and "gif" or "png"
end

local function emoji_url(emoji)
	return string.format("%s%s.%s?size=128&quality=lossless", EMOJI_CDN, emoji.id, emoji_extension(emoji))
end

local function emoji_expression(emoji)
	return {
		name = emoji.name,
		url = emoji_url(emoji),
		filename = emoji.name .. "." .. emoji_extension(emoji),
		settings = "emoji",
		upload = "Upload Emoji",
		unavailable = "EMOJI_UPLOADS_UNAVAILABLE",
	}
end

local function file_stem(name)
	local stem = name:gsub("[^%w_-]+", "_"):gsub("^_+", ""):gsub("_+$", "")
	return stem != "" and stem or "sticker"
end

local function sticker_extension(sticker)
	return sticker.format_type == GIF and "gif" or "png"
end

local function sticker_url(sticker)
	return STICKER_CDN .. sticker.id .. "." .. sticker_extension(sticker) .. "?size=320"
end

local function sticker_expression(sticker)
	return {
		name = sticker.name,
		url = sticker_url(sticker),
		filename = file_stem(sticker.name) .. "." .. sticker_extension(sticker),
		settings = "stickers",
		upload = "Create Sticker",
		unavailable = "STICKER_UPLOADS_UNAVAILABLE",
	}
end

local function copy_url(url)
	local copied = astral.ui.copy(url)
	astral.ui.toast(t("EXPRESSION_TOOLS"), copied == false and t("COULD_NOT_COPY") or t("URL_COPIED"))
end

local function upload(expression, guild)
	astral.net.request({ url = expression.url, timeout_ms = 15000 }, function(response)
		local bytes = response
			and response.status == 200
			and response.body_base64
			and astral.base64.decode(response.body_base64)
		if not bytes or bytes == "" then
			astral.ui.toast(t("EXPRESSION_TOOLS"), t("COULD_NOT_FETCH", { name = expression.name }))
			return
		end
		if not astral.media.offer_pick(bytes, expression.filename) then
			astral.ui.toast(t("EXPRESSION_TOOLS"), t(expression.unavailable))
			return
		end
		astral.ui.dismiss()
		astral.time.after(DISMISS_DELAY_MS, function()
			astral.ui.open($"discord://-/guilds/{guild.id}/settings/{expression.settings}")
		end)
		astral.ui.toast(t("EXPRESSION_TOOLS"), t("CLONING", { name = expression.name, guild = guild.name }))
		astral.time.after(UPLOAD_DELAY_MS, function()
			astral.ui.press(expression.upload)
		end)
	end)
end

local function matching(guilds, query)
	local wanted = query:lower()
	local found = {}
	for _, guild in ipairs(guilds) do
		if wanted == "" or guild.name:lower():find(wanted, 1, true) then
			found[#found + 1] = guild
		end
	end
	return found
end

local function clone_items(guilds, query, by_action)
	local items = {
		{ type = astral.SheetItemType.Input, key = "search", value = query, placeholder = t("SEARCH_SERVERS"), submit_label = t("SEARCH"), action = "search" },
		{ type = astral.SheetItemType.Heading, text = t("YOUR_SERVERS") },
	}
	local shown = matching(guilds, query)
	if #guilds == 0 then
		items[#items + 1] = { type = astral.SheetItemType.Text, text = t("NO_OWNED_SERVERS") }
	elseif #shown == 0 then
		items[#items + 1] = { type = astral.SheetItemType.Text, text = t("NO_SERVERS_MATCH") }
	end
	for _, guild in ipairs(shown) do
		local action = $"guild:{guild.id}"
		by_action[action] = guild
		items[#items + 1] = {
			type = astral.SheetItemType.Row,
			action = action,
			items = { { type = astral.SheetItemType.Text, text = guild.name } },
		}
	end
	return items
end

local function clone_sheet(expression)
	local guilds = managed_guilds()
	local by_action = {}
	local function spec(query)
		return { title = t("CLONE_TO_SERVER"), items = clone_items(guilds, query, by_action), expanded = true }
	end
	local sheet
	sheet = astral.ui.sheet(spec(""), function(action, value)
		if action == "search" then
			sheet:update(spec(type(value) == "string" and value or ""))
			return
		end
		local guild = by_action[action]
		if guild then
			sheet:close()
			upload(expression, guild)
		end
	end)
end

astral.ui.insert($"image:{EMOJI_CDN}", function(node)
	local emoji = emoji_from_url(node.key)
	if emoji then
		current = emoji
	end
	return nil
end)

astral.ui.patch("Copy Emoji Image Link", || -> current and { radius = 0 } or nil)

astral.ui.insert(MENU, function()
	if not current then
		return nil
	end
	return {
		divider(),
		menu_row(t("COPY_URL"), "res://ic_mana_link", "url"),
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
	if action == "url" then
		copy_url(emoji_url(emoji))
	elseif action == "markup" then
		local copied = astral.ui.copy(markup(emoji))
		astral.ui.toast(t("EXPRESSION_TOOLS"), copied == false and t("COULD_NOT_COPY") or t("MARKUP_COPIED"))
	elseif action == "clone" then
		clone_sheet(emoji_expression(emoji))
	end
end)

local FRECENCY = "/users/@me/settings-proto/2"
local FAVORITE_STICKERS = 3
local STICKER_IDS = 1
local LENGTH_DELIMITED, FIXED64 = 2, 1
local STICKER_ANCHOR = "sticker-view-more^"
local DISCORD_FAVORITE_ANCHOR = "sticker-favorite^"
local BUTTON_BACKGROUND = 0x1F97979F

local favorites
local loading = false
local stickers = {}

local function read_varint(bytes, at)
	local value, shift = 0, 0
	repeat
		local byte = bytes:byte(at)
		if not byte or shift > 63 then
			return nil, at
		end
		value = value | ((byte & 0x7F) << shift)
		shift += 7
		at += 1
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
		if number != STICKER_IDS then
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
			for _position, id in ipairs(decode_sticker_ids(payload_of(settings, value_at))) do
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
		if number != FAVORITE_STICKERS then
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

local function sticker_info(sticker)
	if stickers[sticker] == nil then
		stickers[sticker] = false
		astral.discord.request({ method = "GET", path = $"/stickers/{sticker}" }, function(response)
			local ok, body = pcall(astral.json.decode, response.body or "")
			if response.ok and ok and type(body) == "table" and type(body.name) == "string" then
				stickers[sticker] = { id = sticker, name = body.name, format_type = tonumber(body.format_type) }
				astral.ui.refresh()
			end
		end)
	end
	return stickers[sticker] or nil
end

local function sticker_name(sticker)
	local info = sticker_info(sticker)
	return info and info.name or sticker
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
			if id != sticker then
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
				astral.log($"Failed to update favorite sticker {sticker}: HTTP {tostring(response.status)}")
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

local function sticker_button(label, action, position)
	return {
		type = astral.InsertNodeType.View,
		row = true,
		align = astral.Align.Center,
		background = BUTTON_BACKGROUND,
		radius = 8,
		padding = { 21, 10, 21, 10 },
		margin = position == astral.InsertPosition.End and { 0, 8, 0, 0 } or { 0, 0, 0, 8 },
		fill = true,
		justify = astral.Justify.Center,
		action = action,
		children = {
			{ type = astral.InsertNodeType.Text, text = label, size = 14, weight = 600, color = FOREGROUND },
		},
		position = position,
	}
end

local function sticker_tools(sticker, position)
	local info = sticker_info(sticker)
	if not info or info.format_type == LOTTIE then
		return {}
	end
	return {
		sticker_button(t("COPY_URL"), "url", position),
		sticker_button(t("CLONE_STICKER"), "clone", position),
	}
end

local function press_sticker_tool(_, action)
	local sticker = pressed_sticker()
	local info = sticker and sticker_info(sticker)
	if action == "favorite" and sticker then
		toggle_favorite(sticker)
	elseif action == "url" and info then
		copy_url(sticker_url(info))
	elseif action == "clone" and info then
		clone_sheet(sticker_expression(info))
	end
end

astral.ui.insert(STICKER_ANCHOR, function()
	local sticker = pressed_sticker()
	if not sticker then
		return nil
	end
	sticker_info(sticker)
	if favorites == nil then
		refresh_favorites()
	end
	local buttons = {
		sticker_button(is_favorite(sticker) and t("UNFAVORITE") or t("FAVORITE"), "favorite", astral.InsertPosition.Start),
	}
	for _, button in ipairs(sticker_tools(sticker, astral.InsertPosition.Start)) do
		buttons[#buttons + 1] = button
	end
	return buttons
end, press_sticker_tool)

astral.ui.insert(DISCORD_FAVORITE_ANCHOR, function()
	local sticker = pressed_sticker()
	if not sticker then
		return nil
	end
	local tools = sticker_tools(sticker, astral.InsertPosition.End)
	return #tools > 0 and tools or nil
end, press_sticker_tool)
