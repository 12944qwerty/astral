local links = require("lib.links")
local sources = require("lib.sources")
local t = astral.i18n.t

local MAX_REMEMBERED = 200
local HEAD_TIMEOUT_MS = 10000

local clips = {}
local loading = {}
local messages = {}
local order = {}
local preview_ids = {}

local function file_stem(name)
	local stem = tostring(name):gsub("[/\\:%c]", "_"):match("^%s*(.-)%s*$")
	return stem != "" and stem or t("PREVIEW")
end

local function preview_attachment(message_id, index, clip)
	local id = tostring(math.tointeger(tonumber(message_id)) - index)
	preview_ids[id] = true
	return {
		id = id,
		filename = file_stem(clip.title) .. (clip.content_type == "audio/mpeg" and ".mp3" or ".m4a"),
		url = clip.url,
		proxy_url = clip.url,
		content_type = clip.content_type,
		size = clip.size or 0,
		description = t("PREVIEW"),
	}
end

local function real_attachments(attachments)
	local real = {}
	for _, attachment in ipairs(type(attachments) == "table" and attachments or {}) do
		if type(attachment) != "table" or not preview_ids[attachment.id] then
			real[#real + 1] = attachment
		end
	end
	return real
end

local function attachments_for(id, entry)
	local list = real_attachments(entry.attachments)
	local added = false
	for index, href in ipairs(entry.hrefs) do
		local clip = clips[href]
		if clip then
			list[#list + 1] = preview_attachment(id, index, clip)
			added = true
		end
	end
	return list, added
end

local function remember(id, entry)
	if messages[id] == nil then
		order[#order + 1] = id
	end
	messages[id] = entry
	while #order > MAX_REMEMBERED do
		messages[table.remove(order, 1)] = nil
	end
end

local function redraw(id)
	local entry = messages[id]
	if not entry then
		return
	end
	local attachments = attachments_for(id, entry)
	astral.gateway.dispatch("MESSAGE_UPDATE", { id = id, channel_id = entry.channel_id, attachments = attachments })
end

local function measured(clip, done)
	astral.net.request({ url = clip.url, method = "HEAD", timeout_ms = HEAD_TIMEOUT_MS }, function(response)
		local headers = response and response.headers or {}
		clip.size = tonumber(headers["content-length"] or headers["Content-Length"] or "")
		done(clip)
	end)
end

local function load(href, link, id)
	local waiting = loading[href]
	if waiting then
		waiting[#waiting + 1] = id
		return
	end
	loading[href] = { id }
	sources.load_clip(link, function(clip)
		local function finish(found)
			clips[href] = found or false
			local ids = loading[href]
			loading[href] = nil
			if found then
				for _, waiter in ipairs(ids) do
					redraw(waiter)
				end
			end
		end
		if clip then
			measured(clip, finish)
		else
			finish(nil)
		end
	end)
end

local function prepare(message)
	if type(message) != "table" or type(message.id) != "string" or not tonumber(message.id) then
		return false
	end
	local entry = messages[message.id] or { hrefs = {} }
	entry.channel_id = message.channel_id or entry.channel_id
	if type(message.attachments) == "table" then
		entry.attachments = real_attachments(message.attachments)
	end
	local known = {}
	for _, href in ipairs(entry.hrefs) do
		known[href] = true
	end
	for _, link in ipairs(links.in_message(message)) do
		if not known[link.href] then
			entry.hrefs[#entry.hrefs + 1] = link.href
			known[link.href] = true
		end
		if clips[link.href] == nil then
			load(link.href, link, message.id)
		end
	end
	if #entry.hrefs == 0 then
		return false
	end
	remember(message.id, entry)
	local attachments, added = attachments_for(message.id, entry)
	if not added then
		return false
	end
	message.attachments = attachments
	return true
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
		local listed = astral.json.decode(response.body)
		if type(listed) != "table" then
			return nil
		end
		local changed = false
		for _, message in ipairs(listed) do
			message.channel_id = message.channel_id or request.path:match("/channels/(%d+)/")
			changed = prepare(message) or changed
		end
		return changed and { body = astral.json.encode(listed) } or nil
	end,
})

astral.on_stop = function()
	for id, entry in pairs(messages) do
		local _, added = attachments_for(id, entry)
		if added then
			astral.gateway.dispatch("MESSAGE_UPDATE", { id = id, channel_id = entry.channel_id, attachments = real_attachments(entry.attachments) })
		end
	end
end
