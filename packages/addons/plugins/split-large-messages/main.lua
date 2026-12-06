local STANDARD_LIMIT, NITRO_LIMIT = 2000, 4000
local NITRO = 2
local SLOWMODE_BUFFER_MS = 250
local t = astral.i18n.t
local settings = astral.settings.values
local Permission = astral.Permission

local section = astral.settings.section(t("SPLITTING"))
section:choice("mode", t("MODE"), {
	astral.settings.option("newlines", t("MODE_NEWLINES")),
	astral.settings.option("spaces", t("MODE_SPACES")),
	astral.settings.option("characters", t("MODE_CHARACTERS")),
}, "newlines")
astral.settings.number("delay", t("DELAY"), { min = 1, max = 10, step = 1, default = 1, subtitle = t("DELAY_SUBTITLE"), section = t("SPLITTING") })
astral.settings.number("maxParts", t("MAX_PARTS"), { min = 2, max = 20, step = 1, default = 5, subtitle = t("MAX_PARTS_SUBTITLE"), section = t("SPLITTING") })

local premium = tonumber(astral.storage.get("premium_type")) or 0

astral.events.on(astral.Event.Gateway, function(event)
	local user = type(event.data) == "table" and (event.type == "READY" and event.data.user or event.data) or nil
	if type(user) == "table" and user.premium_type != nil and (event.type == "READY" or user.id == astral.discord.me()) then
		premium = tonumber(user.premium_type) or 0
		astral.storage.set("premium_type", premium)
	end
	return nil
end, { "READY", "USER_UPDATE" })

local function limit()
	return premium == NITRO and NITRO_LIMIT or STANDARD_LIMIT
end

local function codepoints(text)
	local ok, list = pcall(function()
		local points = {}
		for _, code in utf8.codes(text) do
			points[#points + 1] = code
		end
		return points
	end)
	return ok and list or nil
end

local function units(code)
	return code > 0xFFFF and 2 or 1
end

local SEPARATORS = {
	newlines = { { 10, 10 }, { 10 }, { 46, 32 }, { 32 } },
	spaces = { { 32 } },
}
local FENCE_ROOM = 4
local NEWLINE, SPACE, TAB, RETURN = 10, 32, 9, 13

local function ends_with(points, index, separator)
	local start = index - #separator + 1
	for offset, code in ipairs(separator) do
		if points[start + offset - 1] != code then
			return false
		end
	end
	return true
end

local function boundary_after(points, first, last, mode)
	local separators = SEPARATORS[mode]
	if not separators then
		return last
	end
	local floor = first + (last - first) // 2
	for _, separator in ipairs(separators) do
		for index = last, floor + 1, -1 do
			if ends_with(points, index, separator) then
				return index
			end
		end
	end
	return last
end

local function open_fence(text)
	local language
	for found in text:gmatch("```(%S*)") do
		if language == nil then
			language = found
		else
			language = nil
		end
	end
	return language
end

local function is_space(code)
	return code == SPACE or code == TAB or code == RETURN or code == NEWLINE
end

local function after_blank_line(points, first)
	local index, line_end = first, nil
	while index <= #points and is_space(points[index]) do
		if points[index] == NEWLINE then
			line_end = index
		end
		index += 1
	end
	return line_end and line_end + 1 or first
end

local function units_between(points, first, last)
	local total = 0
	for index = first, last do
		total += units(points[index])
	end
	return total
end

local function split(text, size, mode)
	local points = codepoints(text)
	if not points then
		return nil
	end
	local exact = mode == "characters"
	local chunks, first, reopen = {}, 1, ""
	while first <= #points do
		local reopen_units = #reopen
		if reopen_units + units_between(points, first, #points) <= size then
			chunks[#chunks + 1] = reopen .. utf8.char(table.unpack(points, first, #points))
			break
		end
		local room = size - reopen_units - (exact and 0 or FENCE_ROOM)
		local used, last = 0, first - 1
		while last < #points and used + units(points[last + 1]) <= room do
			last += 1
			used += units(points[last])
		end
		local cut = boundary_after(points, first, last, mode)
		local part = reopen .. utf8.char(table.unpack(points, first, cut))
		local language
		if not exact then
			part = part:gsub("%s+$", "")
			language = open_fence(part)
			if language then
				part ..= "\n```"
			end
		end
		chunks[#chunks + 1] = part
		first = exact and cut + 1 or after_blank_line(points, cut + 1)
		reopen = language and ("```" .. language .. "\n") or ""
	end
	return chunks
end

local function length(text)
	local points = codepoints(text)
	if not points then
		return #text
	end
	local total = 0
	for _, code in ipairs(points) do
		total += units(code)
	end
	return total
end

local function send_delay(channel)
	local delay = (tonumber(settings.delay) or 1) * 1000
	local guild = astral.discord.channel_guild(channel)
	if not guild then
		return delay
	end
	local me = astral.discord.me()
	local granted = me and astral.discord.permissions(guild, me, channel)
	if granted and (granted & (Permission.MANAGE_MESSAGES | Permission.MANAGE_CHANNELS)) != 0 then
		return delay
	end
	local record = astral.discord.stored("channels", $"{guild}:{channel}")
	local slowmode = type(record) == "table" and tonumber(record.rate_limit_per_user) or 0
	return math.max(delay, slowmode * 1000 + SLOWMODE_BUFFER_MS)
end

local function send_rest(channel, chunks, index, delay)
	if index > #chunks then
		return
	end
	astral.time.after(delay, function()
		astral.discord.request({
			method = "POST",
			path = $"/channels/{channel}/messages",
			body = { content = chunks[index] },
		}, function(response)
			if not response.ok then
				astral.log($"Failed to send part {index} of {#chunks} to channel {channel}:", response.status, response.error)
				astral.ui.toast(t("PARTIAL"))
				return
			end
			send_rest(channel, chunks, index + 1, delay)
		end)
	end)
end

local function intercept(request)
	local channel = request.path:match("/channels/(%d+)/messages$")
	local body = astral.json.decode(request.body or "")
	if not channel or type(body) != "table" or type(body.content) != "string" or length(body.content) <= limit() then
		return nil
	end
	local chunks = split(body.content, limit(), settings.mode or "newlines")
	if not chunks or #chunks < 2 or #chunks > (tonumber(settings.maxParts) or 5) then
		return nil
	end
	body.content = chunks[1]
	send_rest(channel, chunks, 2, send_delay(channel))
	return { body = astral.json.encode(body) }
end

astral.net.intercept({ method = "POST", path = "^/api/v%d+/channels/%d+/messages$", request = intercept })
