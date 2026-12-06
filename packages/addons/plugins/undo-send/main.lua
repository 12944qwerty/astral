local TICK = 1000
local t = astral.i18n.t
local settings = astral.settings.values

astral.settings.number("seconds", t("SECONDS"), { min = 2, max = 30, step = 1, default = 5, subtitle = t("SECONDS_SUBTITLE") })

local function sending_text(seconds)
	return t("SENDING", { seconds = seconds })
end

local function sent_message(request)
	local body = astral.json.decode(request.body or "")
	return type(body) == "table" and body or {}
end

local function unsent_message(hold)
	local me = astral.discord.me()
	return {
		id = hold.nonce,
		nonce = hold.nonce,
		channel_id = hold.channel,
		content = hold.content or "",
		type = 0,
		flags = 0,
		author = me and astral.discord.user(me) or { id = me },
		timestamp = astral.time.iso(astral.time.now_ms()),
		attachments = {},
		embeds = {},
		mentions = {},
		mention_roles = {},
	}
end

local function undo(hold)
	hold.done = true
	hold.toast:close()
	astral.net.respond(hold.id, {
		status = 200,
		headers = { ["content-type"] = "application/json" },
		body = astral.json.encode(unsent_message(hold)),
	})
	if hold.nonce then
		astral.messages.delete_local(hold.channel, hold.nonce)
	end
	if hold.content and hold.content != "" then
		astral.ui.insert_text(hold.content, { replace = true })
	end
end

local function tick(hold)
	if hold.done then
		return
	end
	if hold.left <= 0 then
		hold.done = true
		hold.toast:close()
		astral.net.release(hold.id)
		return
	end
	hold.toast:update({ content = sending_text(hold.left) })
	hold.left -= 1
	astral.time.after(TICK, || -> tick(hold))
end

local function hold_send(request)
	local channel = request.path:match("/channels/(%d+)/messages$")
	if not channel then
		return nil
	end
	local message = sent_message(request)
	local hold = {
		id = request.id,
		channel = channel,
		nonce = message.nonce,
		content = message.content,
		left = math.floor(tonumber(settings.seconds) or 5),
	}
	hold.toast = astral.toasts.show({
		content = sending_text(hold.left),
		duration = 0,
		icon = "HourglassIcon",
		buttons = { { content = t("UNDO"), on_press = || -> undo(hold) } },
	})
	tick(hold)
	return astral.net.HOLD
end

astral.net.intercept({ method = "POST", path = "^/api/v%d+/channels/%d+/messages$", request = hold_send })
