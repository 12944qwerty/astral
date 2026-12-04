local TICK = 1000
local SETTLE = 400
local SLOWMODE_CODE = 20016
local t = astral.i18n.t
local Permission = astral.Permission

local sent_at = {}
local blocked_until = {}
local lines = {}

local function rate_limit(channel, guild)
	local record = astral.discord.stored("channels", $"{guild}:{channel}")
	return type(record) == "table" and tonumber(record.rate_limit_per_user) or 0
end

local function exempt(channel, guild)
	local me = astral.discord.me()
	if not me then
		return false
	end
	local granted = astral.discord.permissions(guild, me, channel)
	return granted != nil
		and astral.permissions.any(granted, Permission.ADMINISTRATOR, Permission.MANAGE_MESSAGES, Permission.MANAGE_CHANNELS)
end

local function ready_at(channel)
	local guild = astral.discord.channel_guild(channel)
	if not guild or exempt(channel, guild) then
		return blocked_until[channel] or 0
	end
	local cooldown = sent_at[channel] and sent_at[channel] + rate_limit(channel, guild) * 1000 or 0
	return math.max(cooldown, blocked_until[channel] or 0)
end

local function seconds_left(channel)
	return math.ceil((ready_at(channel) - astral.time.now_ms()) / 1000)
end

local function waiting_text(channel)
	return t("WAITING", { seconds = math.max(1, seconds_left(channel)) })
end

local process

local function finish(channel, hold, send)
	local line = lines[channel]
	if not line or line[1] != hold then
		return
	end
	if hold.toast then
		hold.toast.close()
	end
	if send then
		line.sending = true
		sent_at[channel] = astral.time.now_ms()
		astral.net.release(hold.id)
		return
	end
	table.remove(line, 1)
	astral.net.respond(hold.id, {
		status = 429,
		headers = { ["content-type"] = "application/json" },
		body = astral.json.encode({ message = "Slowmode", code = SLOWMODE_CODE, retry_after = math.max(0, seconds_left(channel)) }),
	})
	process(channel)
end

local function tick(channel, hold)
	if lines[channel] == nil or lines[channel][1] != hold then
		return
	end
	if seconds_left(channel) <= 0 then
		astral.time.after(SETTLE, || -> finish(channel, hold, true))
		return
	end
	hold.toast.update({ content = waiting_text(channel) })
	astral.time.after(TICK, || -> tick(channel, hold))
end

function process(channel)
	local line = lines[channel]
	local hold = line and line[1]
	if not hold or line.sending then
		if line and #line == 0 then
			lines[channel] = nil
		end
		return
	end
	if seconds_left(channel) <= 0 then
		finish(channel, hold, true)
		return
	end
	hold.toast = astral.toasts.show({
		content = waiting_text(channel),
		duration = 0,
		icon = "HourglassIcon",
		buttons = { { content = t("CANCEL"), on_press = || -> finish(channel, hold, false) } },
	})
	tick(channel, hold)
end

local function channel_of(request)
	return request.path:match("/channels/(%d+)/messages$")
end

local function hold_send(request)
	local channel = channel_of(request)
	if not channel then
		return nil
	end
	if lines[channel] == nil and seconds_left(channel) <= 0 then
		sent_at[channel] = astral.time.now_ms()
		return nil
	end
	local line = lines[channel] or {}
	lines[channel] = line
	line[#line + 1] = { id = request.id }
	if #line == 1 then
		process(channel)
	end
	return astral.net.HOLD
end

local function settle(request, response)
	local channel = channel_of(request)
	if not channel then
		return nil
	end
	local now = astral.time.now_ms()
	local status = tonumber(response.status) or 0
	if status >= 200 and status < 300 then
		sent_at[channel] = now
	elseif status == 429 then
		local body = astral.json.decode(response.body or "")
		if type(body) == "table" and body.code == SLOWMODE_CODE then
			blocked_until[channel] = now + math.ceil((tonumber(body.retry_after) or 0) * 1000)
		end
	else
		sent_at[channel] = nil
	end
	local line = lines[channel]
	if line and line.sending and line[1] and line[1].id == request.id then
		line.sending = nil
		table.remove(line, 1)
		process(channel)
	end
	return nil
end

astral.net.intercept({ method = "POST", path = "^/api/v%d+/channels/%d+/messages$", request = hold_send, response = settle })
