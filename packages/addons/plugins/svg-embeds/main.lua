local MAX_SVG_BYTES = 2 * 1024 * 1024
local MAX_IMAGE_BYTES = 25 * 1024 * 1024
local MAX_CACHED = 48
local PNG_TYPE = "image/png"

local FORMATS = {
	svg = { limit = MAX_SVG_BYTES },
	tif = { limit = MAX_IMAGE_BYTES },
	tiff = { limit = MAX_IMAGE_BYTES },
	bmp = { limit = MAX_IMAGE_BYTES },
	ico = { limit = MAX_IMAGE_BYTES },
	heic = { limit = MAX_IMAGE_BYTES, proxied = true },
	heif = { limit = MAX_IMAGE_BYTES, proxied = true },
}

local PATHS = {
	"%.[sS][vV][gG]$",
	"%.[tT][iI][fF][fF]?$",
	"%.[bB][mM][pP]$",
	"%.[iI][cC][oO]$",
	"%.[hH][eE][iI][cCfF]$",
}

local drawn = {}
local order = {}
local waiting = {}

local function extension(name)
	return type(name) == "string" and name:match("%.([%w]+)$") and name:match("%.([%w]+)$"):lower() or nil
end

local function format_of(attachment)
	if type(attachment) != "table" or type(attachment.id) != "string" then
		return nil
	end
	local format = FORMATS[extension(attachment.filename) or ""]
	if not format or (tonumber(attachment.size) or 0) > format.limit then
		return nil
	end
	return format
end

local function with_png_format(url)
	return url .. (url:find("?", 1, true) and "&" or "?") .. "format=png"
end

local function source_url(attachment, format)
	if format.proxied and type(attachment.proxy_url) == "string" then
		return with_png_format(attachment.proxy_url)
	end
	return attachment.url
end

local function signed_query(url)
	local kept = {}
	for _, name in ipairs({ "ex", "is", "hm" }) do
		local value = url:match("[?&]" .. name .. "=([^&]+)")
		if value then
			kept[#kept + 1] = name .. "=" .. value
		end
	end
	return #kept > 0 and "?" .. table.concat(kept, "&") or ""
end

local function requested_source(url, format)
	local base = url:match("^([^?]+)")
	local signed = base .. signed_query(url)
	if format.proxied then
		return with_png_format(signed)
	end
	return (signed:gsub("^https://media%.discordapp%.net/", "https://cdn.discordapp.com/"))
end

local function remember(id, entry)
	if drawn[id] == nil then
		order[#order + 1] = id
	end
	drawn[id] = entry
	while #order > MAX_CACHED do
		drawn[table.remove(order, 1)] = nil
	end
end

local function as_png(attachment, entry)
	attachment.content_type = PNG_TYPE
	attachment.width = entry.width
	attachment.height = entry.height
	attachment.filename = (attachment.filename:gsub("%.[%w]+$", "")) .. ".png"
end

local function copy(attachments)
	local copied = {}
	for index, attachment in ipairs(attachments) do
		local fields = {}
		for key, value in pairs(attachment) do
			fields[key] = value
		end
		copied[index] = fields
	end
	return copied
end

local function rewrite(attachments)
	local changed = false
	for _, attachment in ipairs(attachments) do
		local entry = format_of(attachment) and drawn[attachment.id]
		if entry and entry.data then
			as_png(attachment, entry)
			changed = true
		end
	end
	return changed
end

local function redraw(message)
	local attachments = copy(message.attachments)
	if rewrite(attachments) then
		astral.gateway.dispatch("MESSAGE_UPDATE", { id = message.id, channel_id = message.channel_id, attachments = attachments })
	end
end

local function convert(id, url, done)
	local callbacks = waiting[id]
	if callbacks then
		callbacks[#callbacks + 1] = done
		return
	end
	waiting[id] = { done }
	remember(id, { pending = true })
	astral.image.convert(url, function(png)
		remember(id, png and { data = astral.base64.encode(png.data), width = png.width, height = png.height } or { failed = true })
		local finished = waiting[id]
		waiting[id] = nil
		for _, callback in ipairs(finished) do
			callback(drawn[id])
		end
	end)
end

local function draw(attachment, format, message)
	convert(attachment.id, source_url(attachment, format), function(entry)
		if entry and entry.data then
			redraw(message)
		end
	end)
end

local function prepare(message)
	if type(message) != "table" or type(message.attachments) != "table" then
		return false
	end
	local snapshot = { id = message.id, channel_id = message.channel_id, attachments = copy(message.attachments) }
	for _, attachment in ipairs(message.attachments) do
		local format = format_of(attachment)
		if format and drawn[attachment.id] == nil and type(message.id) == "string" then
			draw(attachment, format, snapshot)
		end
	end
	return rewrite(message.attachments)
end

astral.events.on(astral.Event.Gateway, function(event)
	return prepare(event.data) and event.data or nil
end, { "MESSAGE_CREATE", "MESSAGE_UPDATE" })

astral.net.intercept({
	method = "GET",
	path = "^/api/v%d+/channels/%d+/messages$",
	response = function(request, response)
		if response.status != 200 then
			return nil
		end
		local messages = astral.json.decode(response.body)
		if type(messages) != "table" then
			return nil
		end
		local changed = false
		for _, message in ipairs(messages) do
			message.channel_id = message.channel_id or request.path:match("/channels/(%d+)/")
			changed = prepare(message) or changed
		end
		return changed and { body = astral.json.encode(messages) } or nil
	end,
})

local function png_response(entry)
	return { status = 200, headers = { ["content-type"] = PNG_TYPE, ["cache-control"] = "max-age=86400" }, body_base64 = entry.data }
end

local function serve(request)
	local id = request.path:match("^/attachments/%d+/(%d+)/")
	local format = FORMATS[extension(request.path) or ""]
	local entry = id and drawn[id]
	if not id or not format or (entry and entry.failed) then
		return nil
	end
	if entry and entry.data then
		return png_response(entry)
	end
	convert(id, requested_source(request.url, format), function(converted)
		if converted and converted.data then
			astral.net.respond(request.id, png_response(converted))
		else
			astral.net.release(request.id)
		end
	end)
	return astral.net.HOLD
end

for _, pattern in ipairs(PATHS) do
	astral.net.intercept({ method = "GET", path = "^/attachments/%d+/%d+/[^/]+" .. pattern, request = serve })
end
