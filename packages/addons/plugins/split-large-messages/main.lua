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

local function boundary_after(points, first, last, mode)
	if mode == "characters" then
		return last
	end
	local wanted = mode == "newlines" and { 10 } or { 32 }
	if mode == "newlines" then
		wanted[2] = 32
	end
	for _, code in ipairs(wanted) do
		for index = last, first + 1, -1 do
			if points[index] == code then
				return index
			end
		end
	end
	return last
end

local function split(text, size, mode)
	local points = codepoints(text)
	if not points then
		return nil
	end
	local chunks, first = {}, 1
	while first <= #points do
		local used, last = 0, first - 1
		while last < #points and used + units(points[last + 1]) <= size do
			last += 1
			used += units(points[last])
		end
		local cut = last < #points and boundary_after(points, first, last, mode) or last
		chunks[#chunks + 1] = utf8.char(table.unpack(points, first, cut))
		first = cut + 1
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
