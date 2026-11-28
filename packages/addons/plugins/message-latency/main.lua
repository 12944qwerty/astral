local t = astral.i18n.t
local Pill, Shape = astral.Pill, astral.Shape
local DISCORD_EPOCH = 1420070400000
local SNOWFLAKE_DIVISOR = 4194304
local ANDROID_NONCE_OFFSET = 1471228928
local ANDROID_OFFSET_TOLERANCE = 86400000
local MAXIMUM_TRACKED = 500
local COLORS = {
	danger = 0xFFF23F43,
	muted = 0xFF949BA4,
	positive = 0xFF23A55A,
	warning = 0xFFF0B232,
}

local settings = astral.settings.section(t("INDICATOR"))
settings:number("threshold", t("LATENCY_THRESHOLD"), {
	min = 1,
	max = 10,
	step = 1,
	default = 2,
	subtitle = t("LATENCY_THRESHOLD_SUBTITLE"),
})
settings:switch("milliseconds", t("SHOW_MILLISECONDS"), false, t("SHOW_MILLISECONDS_SUBTITLE"))
settings:switch("ignore_self", t("IGNORE_MY_MESSAGES"), false, t("IGNORE_MY_MESSAGES_SUBTITLE"))
settings:switch("legacy_android", t("DETECT_LEGACY_ANDROID"), true, t("DETECT_LEGACY_ANDROID_SUBTITLE"))

local latencies, order = {}, {}
local current_user

local function snowflake_time(value)
	if type(value) ~= "string" and type(value) ~= "number" then
		return nil
	end
	local digits = tostring(value)
	if #digits == 0 or #digits > 20 or not digits:match("^%d+$") then
		return nil
	end
	local remainder, quotient = 0, {}
	for index = 1, #digits do
		local current = remainder * 10 + digits:byte(index) - 48
		local next_digit = current // SNOWFLAKE_DIVISOR
		remainder = current - next_digit * SNOWFLAKE_DIVISOR
		if #quotient > 0 or next_digit > 0 then
			quotient[#quotient + 1] = string.char(48 + next_digit)
		end
	end
	local timestamp = tonumber(table.concat(quotient))
	return timestamp and timestamp + DISCORD_EPOCH or nil
end

local function format_duration(milliseconds, show_milliseconds)
	local parts, units =
		{}, {
			{ size = 86400000, key = "DAYS" },
			{ size = 3600000, key = "HOURS" },
			{ size = 60000, key = "MINUTES" },
			{ size = 1000, key = "SECONDS" },
		}
	local remaining = milliseconds
	for _, unit in ipairs(units) do
		local count = remaining // unit.size
		remaining = remaining % unit.size
		if count > 0 then
			parts[#parts + 1] = t("DURATION_" .. unit.key, { count = count })
		end
	end
	if show_milliseconds and remaining > 0 then
		parts[#parts + 1] = t("DURATION_MILLISECONDS", { count = remaining })
	end
	if #parts == 0 then
		return t("DURATION_SECONDS", { count = 0 })
	end
	local result = parts[1]
	for index = 2, #parts do
		local key = index == #parts and "DURATION_JOIN_LAST" or "DURATION_JOIN"
		result = t(key, { earlier = result, later = parts[index] })
	end
	return result
end

local function measure(data)
	if type(data) ~= "table" or data.nonce == nil or data.id == nil then
		return nil
	end
	if type(data.author) == "table" and data.author.bot then
		return nil
	end
	local sent, received = snowflake_time(data.nonce), snowflake_time(data.id)
	if not sent or not received then
		return nil
	end
	return {
		author_id = type(data.author) == "table" and data.author.id or nil,
		delta = received - sent,
	}
end

local function display_details(record)
	if astral.settings.get("ignore_self", false) and record.author_id and record.author_id == current_user then
		return nil
	end
	local delta = record.delta
	local show_milliseconds = astral.settings.get("milliseconds", false)
	if not show_milliseconds then
		delta = delta >= 0 and ((delta + 500) // 1000) * 1000 or -(((-delta + 500) // 1000) * 1000)
	end
	local android_client = false
	if -delta >= ANDROID_NONCE_OFFSET - ANDROID_OFFSET_TOLERANCE then
		delta = delta + ANDROID_NONCE_OFFSET
		android_client = astral.settings.get("legacy_android", true) == true
	end
	local latency = math.abs(delta)
	local threshold = (astral.settings.get("threshold", 2) or 2) * 1000
	local display_delta = latency >= threshold and format_duration(latency, show_milliseconds) or nil
	if display_delta == nil and not android_client then
		return nil
	end
	local ahead = delta < 0
	local fill = { "warning", "warning", "muted" }
	if android_client then
		fill = { "positive", "positive", "muted" }
	elseif delta >= 120000 or ahead then
		fill = { "muted", "muted", "muted" }
	elseif delta >= threshold * 2 then
		fill = { "danger", "muted", "muted" }
	end
	return {
		ahead = ahead,
		android_client = android_client,
		delta = latency,
		display_delta = display_delta,
		fill = fill,
	}
end

local function remember(message_id, details)
	if not latencies[message_id] then
		order[#order + 1] = message_id
		if #order > MAXIMUM_TRACKED then
			latencies[table.remove(order, 1)] = nil
		end
	end
	latencies[message_id] = details
end

local function record_for(node)
	if not node.message_id then
		return nil
	end
	local record = latencies[node.message_id]
	if record then
		return record
	end
	if not node.channel_id then
		return nil
	end
	local message = astral.discord.message(node.channel_id, node.message_id)
	record = measure(message)
	if record then
		remember(node.message_id, record)
	end
	return record
end

local function tooltip(details)
	if not details.display_delta then
		return t("TOOLTIP_OLD_ANDROID_CLIENT")
	end
	local key = details.ahead and "TOOLTIP_CLOCK_AHEAD" or "TOOLTIP_DELAYED"
	local message = t(key, { duration = details.display_delta })
	if details.android_client then
		return t("TOOLTIP_WITH_OLD_ANDROID_CLIENT", { message = message })
	end
	return message
end

astral.events.on(astral.Event.Gateway, function(event)
	if event.type == "READY" and type(event.data.user) == "table" then
		current_user = event.data.user.id
		astral.ui.refresh()
		return nil
	end
	local data = event.data
	local record = measure(data)
	if not record then
		return nil
	end
	remember(tostring(data.id), record)
	astral.ui.refresh()
	return nil
end, { "READY", "MESSAGE_CREATE" })

for _, key in ipairs({ "threshold", "milliseconds", "ignore_self", "legacy_android" }) do
	astral.settings.on_change(key, function()
		astral.ui.refresh()
	end)
end

astral.ui.decorate(astral.Target.MessageAuthor, function(node)
	local record = record_for(node)
	local details = record and display_details(record)
	if not details then
		return nil
	end
	local fill = details.fill
	return Pill(details.display_delta or t("OLD_ANDROID_CLIENT"), {
		colors = { COLORS[fill[1]], COLORS[fill[2]], COLORS[fill[3]] },
	}):shaped(Shape.Bars):on_press("message-latency")
end, function(node, action)
	local record = action == "message-latency" and record_for(node)
	local details = record and display_details(record)
	if details then
		astral.ui.tooltip(tooltip(details))
	end
end)
