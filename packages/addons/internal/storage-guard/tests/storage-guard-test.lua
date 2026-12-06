local storage = { free = 900 * 1024 * 1024, low = false }
local toasts = {}
local foreground
astral = {
	Event = { AddonsChange = "addons.change", AppForeground = "app.foreground" },
	i18n = {
		t = |key| -> key == "LOW" and "left {free}" or (key == "FAILED" and "lost {file}" or key),
	},
	client = {
		storage = || -> storage,
	},
	toasts = {
		warning = function(title, options)
			toasts[#toasts + 1] = { title = title, content = options.content, duration = options.duration }
		end,
	},
	events = {
		on = function(event, fn)
			assert(event == "app.foreground")
			foreground = fn
		end,
	},
}
dofile(arg[1])
assert(#toasts == 0)
storage = { free = 100 * 1024 * 1024, low = true }
foreground()
assert(#toasts == 1 and toasts[1].content == "left 100 MB" and toasts[1].duration == 0)
foreground()
assert(#toasts == 1)
storage = { free = 900 * 1024 * 1024, low = false }
foreground()
storage = { free = 50 * 1024 * 1024, low = true }
foreground()
assert(#toasts == 2)
storage = { free = 50 * 1024 * 1024, low = true, failed_at = 5, failed_file = "settings.toml" }
foreground()
assert(#toasts == 3 and toasts[3].content == "lost settings.toml")
foreground()
assert(#toasts == 3)
