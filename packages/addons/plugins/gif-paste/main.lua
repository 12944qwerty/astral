local GIF_LOCATION = "gif_reply"
local PICK_WINDOW_MS = 3000
local CLEANUP_DELAYS_MS = { 150, 1500, 5000 }

local last_pick = { url = nil, at = 0 }

astral.events.on(astral.Event.GifPick, function(pick)
	if type(pick.url) == "string" and pick.url ~= "" then
		astral.ui.insert_text(pick.url .. " ")
		last_pick = { url = pick.url, at = astral.time.now_ms() }
	end
	pcall(astral.ui.focus_composer)
	return true
end)

local function header(request, name)
	for key, value in pairs(request.headers or {}) do
		if type(key) == "string" and key:lower() == name then
			return value
		end
	end
	return nil
end

local function from_gif_picker(request)
	local encoded = header(request, "x-context-properties")
	if type(encoded) ~= "string" then
		return false
	end
	local properties = astral.base64.decode(encoded)
	local decoded = properties and astral.json.decode(properties)
	return type(decoded) == "table" and decoded.location == GIF_LOCATION
end

local function sent_message(request)
	local message = astral.json.decode(request.body or "")
	if type(message) ~= "table" then
		return nil
	end
	return message
end

local function restore_reply(channel_id, message)
	local reference = message.message_reference
	local reference_channel = type(reference) == "table" and reference.channel_id or channel_id
	local reference_message = type(reference) == "table" and reference.message_id or nil
	if type(reference_channel) ~= "string" or type(reference_message) ~= "string" then
		return
	end
	local cached = astral.discord.raw_message(reference_channel, reference_message)
	if type(cached) ~= "table" then
		return
	end
	local guild_id = reference.guild_id or astral.discord.channel_guild(reference_channel)
	local channel = { id = reference_channel, guild_id = guild_id }
	local allowed_mentions = type(message.allowed_mentions) == "table" and message.allowed_mentions or {}
	local should_mention = allowed_mentions.replied_user ~= false
	astral.time.after(200, function()
		astral.gateway.dispatch("CREATE_PENDING_REPLY", {
			channel = channel,
			message = cached,
			shouldMention = should_mention,
			showMentionToggle = guild_id ~= nil,
		})
	end)
end

astral.net.intercept({
	method = "POST",
	path = "^/api/v%d+/channels/%d+/messages$",
	request = function(request)
		if not from_gif_picker(request) then
			return nil
		end
		local message = sent_message(request)
		if not message then
			return nil
		end
		local channel_id = request.path:match("/channels/(%d+)/messages")
		local nonce = type(message.nonce) == "string" and message.nonce
			or (math.type(message.nonce) == "integer" and tostring(message.nonce) or nil)
		local just_picked = last_pick.url == message.content and astral.time.now_ms() - last_pick.at < PICK_WINDOW_MS
		if type(message.content) == "string" and message.content ~= "" and not just_picked then
			astral.ui.insert_text(message.content .. " ")
		end
		restore_reply(channel_id, message)
		if nonce then
			for _, delay in ipairs(CLEANUP_DELAYS_MS) do
				astral.time.after(delay, function()
					astral.gateway.dispatch("MESSAGE_DELETE", { id = nonce, channel_id = channel_id })
				end)
			end
		end
		return { status = 204 }
	end,
})
