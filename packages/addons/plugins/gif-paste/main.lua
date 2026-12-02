local GIF_LOCATION = "gif_reply"
local PICK_WINDOW_MS = 3000
local CLEANUP_DELAYS_MS = { 150, 1500, 5000 }
local REPLY_RESTORE_DELAYS_MS = { 200, 800 }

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
	for _, delay in ipairs(REPLY_RESTORE_DELAYS_MS) do
		astral.time.after(delay, function()
			astral.gateway.dispatch("CREATE_PENDING_REPLY", {
				channel = channel,
				message = cached,
				shouldMention = should_mention,
				showMentionToggle = guild_id ~= nil,
			})
		end)
	end
end

local function iso_timestamp(milliseconds)
	local seconds = milliseconds // 1000
	local days, rest = seconds // 86400, seconds % 86400
	local era_days = days + 719468
	local era = era_days // 146097
	local day_of_era = era_days - era * 146097
	local year_of_era = (day_of_era - day_of_era // 1460 + day_of_era // 36524 - day_of_era // 146096) // 365
	local day_of_year = day_of_era - (365 * year_of_era + year_of_era // 4 - year_of_era // 100)
	local month_index = (5 * day_of_year + 2) // 153
	local day = day_of_year - (153 * month_index + 2) // 5 + 1
	local month = month_index < 10 and month_index + 3 or month_index - 9
	local year = year_of_era + era * 400 + (month <= 2 and 1 or 0)
	return string.format(
		"%04d-%02d-%02dT%02d:%02d:%02d.%03d000+00:00",
		year,
		month,
		day,
		rest // 3600,
		rest % 3600 // 60,
		rest % 60,
		milliseconds % 1000
	)
end

local function placeholder_message(id, channel_id, nonce)
	return {
		id = id,
		channel_id = channel_id,
		type = 0,
		content = "",
		nonce = nonce,
		author = {
			id = astral.discord.me() or "0",
			username = "",
			discriminator = "0",
			public_flags = 0,
			flags = 0,
		},
		timestamp = iso_timestamp(astral.time.now_ms()),
		attachments = astral.json.array(),
		embeds = astral.json.array(),
		mentions = astral.json.array(),
		mention_roles = astral.json.array(),
		mention_everyone = false,
		components = astral.json.array(),
		pinned = false,
		tts = false,
		flags = 0,
	}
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
		local placeholder = astral.snowflake.from_time(math.tointeger(astral.time.now_ms()) or 0) or "0"
		for _, delay in ipairs(CLEANUP_DELAYS_MS) do
			astral.time.after(delay, function()
				astral.gateway.dispatch("MESSAGE_DELETE", { id = placeholder, channel_id = channel_id })
				if nonce then
					astral.gateway.dispatch("MESSAGE_DELETE", { id = nonce, channel_id = channel_id })
				end
			end)
		end
		return { status = 200, body = astral.json.encode(placeholder_message(placeholder, channel_id, nonce)) }
	end,
})
