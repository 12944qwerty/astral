local t = astral.i18n.t
local Pill, Shape = astral.Pill, astral.Shape

local MINUTE_MS = 60000
local MINUTES_PER_HOUR, MINUTES_PER_DAY = 60, 1440
local SECONDS_PER_DAY = 86400
local TICK_MS = 30000

local function days_from_civil(year, month, day)
	year = month <= 2 and year - 1 or year
	local era = (year >= 0 and year or year - 399) // 400
	local year_of_era = year - era * 400
	local day_of_year = (153 * (month + (month > 2 and -3 or 9)) + 2) // 5 + day - 1
	local day_of_era = year_of_era * 365 + year_of_era // 4 - year_of_era // 100 + day_of_year
	return era * 146097 + day_of_era - 719468
end

local function parse_iso_ms(text)
	if type(text) != "string" then
		return nil
	end
	local year, month, day, hour, minute, second, rest =
		text:match("^(%d%d%d%d)%-(%d%d)%-(%d%d)T(%d%d):(%d%d):(%d%d)(.*)$")
	if not year then
		return nil
	end
	local fraction = rest:match("^%.(%d+)") or "0"
	local sign, offset_hours, offset_minutes = rest:match("([%+%-])(%d%d):(%d%d)$")
	local offset = sign and (tonumber(offset_hours) * 60 + tonumber(offset_minutes)) * (sign == "+" and 1 or -1) or 0
	local seconds = days_from_civil(tonumber(year), tonumber(month), tonumber(day)) * SECONDS_PER_DAY
		+ tonumber(hour) * 3600
		+ tonumber(minute) * 60
		+ tonumber(second)
		- offset * 60
	return seconds * 1000 + tonumber(fraction:sub(1, 3) .. string.rep("0", 3 - math.min(#fraction, 3)))
end

local function format_remaining(deadline, now)
	local total = math.max(1, math.ceil((deadline - now) / MINUTE_MS))
	local days = total // MINUTES_PER_DAY
	local hours = (total % MINUTES_PER_DAY) // MINUTES_PER_HOUR
	local minutes = total % MINUTES_PER_HOUR
	if days > 0 then
		return hours > 0 and string.format("%dd %dh", days, hours) or string.format("%dd", days)
	end
	if hours > 0 then
		return minutes > 0 and string.format("%dh %dm", hours, minutes) or string.format("%dh", hours)
	end
	return string.format("%dm", minutes)
end

local ticking

local function keep_ticking()
	if ticking then
		return
	end
	ticking = astral.time.every(TICK_MS, function()
		astral.ui.refresh()
	end)
end

local function timeout_remaining(node)
	local member = node.user_id and node:member()
	local deadline = member and parse_iso_ms(member.communication_disabled_until)
	local now = astral.time.now_ms()
	if not deadline or deadline <= now then
		return nil
	end
	return format_remaining(deadline, now)
end

astral.ui.decorate(astral.Target.MessageAuthor, function(node)
	local remaining = timeout_remaining(node)
	if not remaining then
		return nil
	end
	keep_ticking()
	return Pill("• " .. t("TIMEOUT_REMAINING", { remaining = remaining })):shaped(Shape.Text):on_press("timeout")
end, function(node)
	local remaining = timeout_remaining(node)
	if remaining then
		astral.ui.tooltip(t("TIMEOUT_EXPIRES_IN", { remaining = remaining }))
	end
end)
