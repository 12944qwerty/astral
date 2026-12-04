local decorator
local now = 1796180000000
local timers = 0
local members = {}
astral = {
	i18n = {
		t = |key, values| -> (key:gsub("^TIMEOUT_REMAINING$", (values or {}).remaining .. " timeout remaining")),
	},
	time = {
		now_ms = || -> now,
		every = function()
			timers += 1
			return timers
		end,
	},
	ui = {
		decorate = function(_, fn)
			decorator = fn
		end,
		refresh = function() end,
	},
}
astral.Shape = { Text = "text" }
astral.Pill = function(text)
	return {
		text = text,
		shaped = function(self, shape)
			self.shape = shape
			return self
		end,
		on_press = function(self, action)
			self.action = action
			return self
		end,
	}
end
dofile(arg[1])

local function node(user)
	return {
		user_id = user,
		member = || -> members[user],
	}
end

local function iso(ms)
	local seconds = ms // 1000
	local days = seconds // 86400
	local z = days + 719468
	local era = z // 146097
	local doe = z - era * 146097
	local yoe = (doe - doe // 1460 + doe // 36524 - doe // 146096) // 365
	local doy = doe - (365 * yoe + yoe // 4 - yoe // 100)
	local mp = (5 * doy + 2) // 153
	local day = doy - (153 * mp + 2) // 5 + 1
	local month = mp < 10 and mp + 3 or mp - 9
	local year = yoe + era * 400 + (month <= 2 and 1 or 0)
	local rest = seconds % 86400
	return string.format(
		"%04d-%02d-%02dT%02d:%02d:%02d.000000+00:00",
		year,
		month,
		day,
		rest // 3600,
		rest % 3600 // 60,
		rest % 60
	)
end

assert(decorator(node("1")) == nil)
members["1"] = { communication_disabled_until = iso(now + 5 * 60000) }
assert(decorator(node("1")).text == "• 5m timeout remaining" and decorator(node("1")).shape == "text" and timers == 1)
members["1"] = { communication_disabled_until = iso(now + (26 * 60 + 30) * 60000) }
assert(decorator(node("1")).text == "• 1d 2h timeout remaining")
members["1"] = { communication_disabled_until = iso(now + 90 * 60000) }
assert(decorator(node("1")).text == "• 1h 30m timeout remaining" and timers == 1)
members["1"] = { communication_disabled_until = iso(now - 60000) }
assert(decorator(node("1")) == nil)
members["1"] = { communication_disabled_until = "2026-12-02T03:00:00.123+02:00" }
local expected = 1796173200123
now = expected - 2 * 60000
assert(decorator(node("1")).text == "• 2m timeout remaining")
print("show-timeout-duration ok")
