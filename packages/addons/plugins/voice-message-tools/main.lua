local t = astral.i18n.t

local IS_VOICE_MESSAGE = 1 << 13
local FLAT_WAVEFORM = "AEtWPyUaGA4OEAcA"
local FALLBACK_SECONDS = 60
local SPEEDS = { "1.0", "1.5", "2.0", "0.75" }
local CHAT_SPEEDS = "chatSpeeds"
local AUDIO_EXTENSIONS =
	{ mp3 = true, m4a = true, ogg = true, opus = true, wav = true, aac = true, flac = true, caf = true }
local PILL_HEIGHT = 22
local PILL_BACKGROUND = 0x29FFFFFF
local PILL_TEXT = 0xFFF2F3F5
local REMEMBERED_VOICES = 200
local NEXT_LOOKAHEAD = 20

local settings = astral.settings.section(t("SPEED"))
settings:choice("speed", t("SPEED"), {
	astral.settings.option("0.75", "0.75×"),
	astral.settings.option("1.0", "1×"),
	astral.settings.option("1.5", "1.5×"),
	astral.settings.option("2.0", "2×"),
}, "1.0", t("SPEED_SUBTITLE"))
settings:switch("perChat", t("PER_CHAT"), false, t("PER_CHAT_SUBTITLE"))
settings:switch("sendAudio", t("SEND_AUDIO"), true, t("SEND_AUDIO_SUBTITLE"))
settings:switch("showAudio", t("SHOW_AUDIO"), true, t("SHOW_AUDIO_SUBTITLE"))
settings:switch("autoplay", t("AUTOPLAY"), false, t("AUTOPLAY_SUBTITLE"))

local applied
local voices = {}

local function next_speed(current)
	for index, speed in ipairs(SPEEDS) do
		if speed == current then
			return SPEEDS[index % #SPEEDS + 1]
		end
	end
	return SPEEDS[1]
end

local function chat_speeds()
	local stored = astral.storage.get(CHAT_SPEEDS)
	return type(stored) == "table" and stored or {}
end

local function speed_for(channel_id)
	local fallback = astral.settings.values.speed or "1.0"
	if not astral.settings.values.perChat or not channel_id then
		return fallback
	end
	return chat_speeds()[channel_id] or fallback
end

local function apply(channel_id)
	local speed = speed_for(channel_id)
	if speed != applied then
		applied = speed
		astral.media.set_audio_rate(tonumber(speed) or 1)
	end
	return speed
end

local function step(channel_id)
	local next = next_speed(speed_for(channel_id))
	if astral.settings.values.perChat and channel_id then
		local speeds = chat_speeds()
		speeds[channel_id] = next != astral.settings.values.speed and next or nil
		astral.storage.set(CHAT_SPEEDS, speeds)
	else
		astral.settings.set("speed", next)
	end
	apply(channel_id)
	astral.ui.refresh()
end

local function label(speed)
	return (speed:gsub("%.0$", "")) .. "×"
end

local speed_supported = astral.media.set_audio_rate(1) != false

local function pill(action, text, label_text)
	return {
		type = astral.InsertNodeType.View,
		row = true,
		align = astral.Align.Center,
		justify = astral.Justify.Center,
		height = PILL_HEIGHT,
		radius = PILL_HEIGHT / 2,
		background = PILL_BACKGROUND,
		padding = { 8, 0, 8, 0 },
		margin = { 6, 0, 0, 0 },
		fixed = true,
		action = action,
		label = label_text,
		children = {
			{ type = astral.InsertNodeType.Text, text = text, size = 12, weight = 600, color = PILL_TEXT },
		},
	}
end

local function voice_file(node)
	local message = node.channel_id and node.message_id and astral.discord.raw_message(node.channel_id, node.message_id)
	local attachment = type(message) == "table" and type(message.attachments) == "table" and message.attachments[1]
	if type(attachment) != "table" or type(attachment.url) != "string" then
		return nil
	end
	return { url = attachment.url, name = type(attachment.filename) == "string" and attachment.filename or "voice-message.ogg" }
end

local function download(node)
	local file = voice_file(node)
	if not file then
		astral.ui.toast(t("DOWNLOAD_FAILED"))
		return
	end
	local url, name = file.url, file.name
	astral.ui.toast(t("DOWNLOADING", { name = name }))
	astral.ui.share_file(url, name, function(saved)
		if not saved then
			astral.ui.toast(t("DOWNLOAD_FAILED"))
		end
	end)
end

local function pills(node)
	local items = {}
	if speed_supported then
		local speed = apply(node.channel_id)
		items[#items + 1] = pill("speed", label(speed), t("SPEED_BUTTON", { speed = label(speed) }))
	end
	if node.message_id then
		items[#items + 1] = pill("download", "↓", t("DOWNLOAD"))
	end
	return #items > 0 and items or nil
end

for _, control in ipairs({ "Play", "Pause" }) do
	astral.ui.insert({ id = control, path = "^" }, pills, function(node, action)
		if action == "speed" then
			step(node.channel_id)
		elseif action == "download" then
			download(node)
		end
	end)
end

local function audio_name(name)
	local extension = type(name) == "string" and name:match("%.([%w]+)$")
	return extension != nil and AUDIO_EXTENSIONS[extension:lower()] == true
end

local function is_audio(attachment)
	local kind = attachment.content_type
	return (type(kind) == "string" and kind:sub(1, 6) == "audio/") or audio_name(attachment.filename)
end

local function as_voice(message)
	if type(message) != "table" or ((message.flags or 0) & IS_VOICE_MESSAGE) != 0 then
		return false
	end
	local attachments = message.attachments
	if type(attachments) != "table" or #attachments == 0 or not is_audio(attachments[1]) then
		return false
	end
	message.flags = (message.flags or 0) | IS_VOICE_MESSAGE
	for _, attachment in ipairs(attachments) do
		attachment.duration_secs = attachment.duration_secs or FALLBACK_SECONDS
		attachment.waveform = attachment.waveform or FLAT_WAVEFORM
	end
	return true
end

local function snowflake(id)
	return math.tointeger(tonumber(id or "")) or 0
end

local function remember_voice(message)
	if type(message) != "table" or ((message.flags or 0) & IS_VOICE_MESSAGE) == 0 then
		return
	end
	local attachment = type(message.attachments) == "table" and message.attachments[1]
	local channel = message.channel_id
	if not attachment or not attachment.url or not channel then
		return
	end
	local known = voices[channel] or {}
	voices[channel] = known
	for _, voice in ipairs(known) do
		if voice.attachment == attachment.id then
			voice.url = attachment.url
			return
		end
	end
	known[#known + 1] = { message = snowflake(message.id), attachment = attachment.id, url = attachment.url }
	if #known > REMEMBERED_VOICES then
		table.remove(known, 1)
	end
end

local function voice_after(channel, attachment)
	local known = voices[channel] or {}
	local finished = astral.list.find(known, |voice| -> voice.attachment == attachment)
	local bound = finished and finished.message or snowflake(attachment)
	local following
	for _, voice in ipairs(known) do
		local later = voice.message > bound and voice.attachment != attachment
		if later and (not following or voice.message < following.message) then
			following = voice
		end
	end
	return following
end

local function sendable_as_voice(message)
	local attachments = type(message) == "table" and message.attachments
	if type(attachments) != "table" or #attachments == 0 or message.flags then
		return false
	end
	if type(message.content) == "string" and message.content:match("%S") then
		return false
	end
	for _, attachment in ipairs(attachments) do
		if not audio_name(attachment.filename) then
			return false
		end
	end
	return true
end

astral.net.intercept({
	method = "POST",
	path = "^/api/v%d+/channels/%d+/messages$",
	request = function(request)
		if not astral.settings.values.sendAudio then
			return nil
		end
		local ok, message = pcall(astral.json.decode, request.body or "")
		if not ok or not sendable_as_voice(message) then
			return nil
		end
		message.flags = IS_VOICE_MESSAGE
		for _, attachment in ipairs(message.attachments) do
			attachment.duration_secs = attachment.duration_secs or FALLBACK_SECONDS
			attachment.waveform = attachment.waveform or FLAT_WAVEFORM
		end
		return { body = astral.json.encode(message) }
	end,
})

astral.net.intercept({
	method = "GET",
	path = "^/api/v%d+/channels/%d+/messages$",
	response = function(_, response)
		if response.status != 200 then
			return nil
		end
		local ok, messages = pcall(astral.json.decode, response.body or "")
		if not ok or type(messages) != "table" then
			return nil
		end
		if not astral.settings.values.showAudio then
			for _position, message in ipairs(messages) do
				remember_voice(message)
			end
			return nil
		end
		local changed = false
		for _position, message in ipairs(messages) do
			changed = as_voice(message) or changed
			remember_voice(message)
		end
		return changed and { body = astral.json.encode(messages) } or nil
	end,
})

astral.events.on(astral.Event.Gateway, function(event)
	local changed = astral.settings.values.showAudio and as_voice(event.data)
	remember_voice(event.data)
	return changed and event.data or nil
end, { "MESSAGE_CREATE", "MESSAGE_UPDATE" })

astral.events.on(astral.Event.AudioPlayback, function(playback)
	if playback.state != "finish" or not astral.settings.values.autoplay then
		return
	end
	local channel = playback.url:match("/attachments/(%d+)/")
	if not channel then
		return
	end
	local function play(following)
		astral.audio.stream(following.url, { id = following.attachment, title = playback.title })
	end
	local following = voice_after(channel, playback.id)
	if following then
		return play(following)
	end
	local path = $"/channels/{channel}/messages?after={playback.id}&limit={NEXT_LOOKAHEAD}"
	astral.discord.request({ path = path }, function(response)
		local ok, messages = pcall(astral.json.decode, response.ok and response.body or "")
		if not ok or type(messages) != "table" then
			return
		end
		for _position, message in ipairs(messages) do
			remember_voice(message)
		end
		local fetched = voice_after(channel, playback.id)
		if fetched then
			play(fetched)
		end
	end)
end)

astral.settings.on_change("speed", function()
	applied = nil
	astral.ui.refresh()
end)
