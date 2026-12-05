local MESSAGE_LIMIT = 2000
local t = astral.i18n.t
local settings = astral.settings.values

local section = astral.settings.section(t("BURST"))
astral.settings.number("window", t("WINDOW"), { min = 1, max = 60, step = 1, default = 3, subtitle = t("WINDOW_SUBTITLE"), section = t("BURST") })
section:switch("attachments", t("ATTACHMENTS"), false)
section:switch("space", t("SPACE"), false, t("SPACE_SUBTITLE"))

local me
local latest = {}

local function remember(message)
	if type(message) != "table" or not message.id or not message.channel_id then
		return
	end
	latest[message.channel_id] = {
		id = message.id,
		author = type(message.author) == "table" and message.author.id or nil,
		content = message.content or "",
		attachments = #(message.attachments or {}),
	}
end

local function update(message)
	local last = type(message) == "table" and latest[message.channel_id]
	if last and last.id == message.id and type(message.content) == "string" then
		last.content = message.content
	end
end

local function forget(data)
	local last = type(data) == "table" and latest[data.channel_id]
	if last and last.id == data.id then
		latest[data.channel_id] = nil
	end
end

astral.events.on(astral.Event.Gateway, function(event)
	local data = event.data
	if event.type == "READY" then
		me = type(data) == "table" and type(data.user) == "table" and data.user.id or me
	elseif event.type == "MESSAGE_CREATE" then
		remember(data)
	elseif event.type == "MESSAGE_UPDATE" then
		update(data)
	elseif event.type == "MESSAGE_DELETE" then
		forget(data)
	end
	return nil
end, { "READY", "MESSAGE_CREATE", "MESSAGE_UPDATE", "MESSAGE_DELETE" })

local function plain(body)
	return type(body) == "table"
		and type(body.content) == "string"
		and body.content != ""
		and body.message_reference == nil
		and body.sticker_ids == nil
		and body.poll == nil
		and #(body.attachments or {}) == 0
end

local function mergeable(last, now)
	me = me or astral.discord.me()
	if not last or not me or last.author != me then
		return false
	end
	if last.attachments > 0 and not settings.attachments then
		return false
	end
	local window = (tonumber(settings.window) or 3) * 1000
	return now - astral.snowflake.timestamp(last.id) <= window
end

local function merged(last, content)
	return last.content .. (settings.space and " " or "\n") .. content
end

local function burst(request)
	local channel = request.path:match("/channels/(%d+)/messages$")
	local body = astral.json.decode(request.body or "")
	local last = channel and latest[channel]
	if not plain(body) or not mergeable(last, astral.time.now_ms()) then
		return nil
	end
	local content = merged(last, body.content)
	if #content > MESSAGE_LIMIT then
		return nil
	end
	last.content = content
	astral.discord.request({
		method = "PATCH",
		path = $"/channels/{channel}/messages/{last.id}",
		body = { content = content },
	}, function(response)
		local edited = response.ok and astral.json.decode(response.body or "")
		if type(edited) != "table" then
			astral.log($"Failed to merge into message {last.id}:", response.status, response.error)
			astral.net.release(request.id)
			return
		end
		edited.nonce = body.nonce
		astral.net.respond(request.id, {
			status = 200,
			headers = { ["content-type"] = "application/json" },
			body = astral.json.encode(edited),
		})
	end)
	return astral.net.HOLD
end

astral.net.intercept({ method = "POST", path = "^/api/v%d+/channels/%d+/messages$", request = burst })
