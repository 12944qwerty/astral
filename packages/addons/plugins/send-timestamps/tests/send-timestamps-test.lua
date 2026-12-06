package.path = arg[1]:gsub("main.lua$", "?.lua;") .. package.path

local HOUR = 3600 * 1000
local CHRISTMAS_EVE_18_UTC = 1798135200 * 1000
local NOW = CHRISTMAS_EVE_18_UTC - 2 * HOUR

local transform, command, insert_build, insert_action, picker, sheet_handler
local inserted, copied, toasts, sheets, refreshed = {}, {}, {}, {}, 0
local values = {}

astral = {
	i18n = {
		locale = "en-GB",
		t = |key, args| -> args and $"{key}:{args.time or args.style}" or key,
	},
	settings = {
		switch = function() end,
		get = function(key, fallback)
			if values[key] == nil then
				return fallback
			end
			return values[key]
		end,
		on_change = function() end,
	},
	time = {
		now_ms = || -> NOW,
		iso = function(_, options)
			return options and "2026-12-24 17:00" or "2026-12-24 16:00 UTC"
		end,
	},
	messages = {
		transform = function(fn)
			transform = fn
		end,
	},
	commands = {
		register = function(spec)
			command = spec
		end,
	},
	OptionType = { String = "string" },
	SheetItemType = { Row = "row", Column = "column", Text = "text", Icon = "icon", Buttons = "buttons" },
	SheetColor = { Muted = "muted" },
	ButtonStyle = { Secondary = "secondary" },
	InsertNodeType = { View = "view", Image = "image" },
	Justify = { Center = "center" },
	Align = { Center = "center" },
	toasts = {
		show = function(options)
			toasts[#toasts + 1] = options
		end,
	},
	ui = {
		build = { buttons = |entries| -> { type = astral.SheetItemType.Buttons, buttons = entries } },
		insert = function(_, build, action)
			insert_build, insert_action = build, action
		end,
		insert_text = function(text)
			inserted[#inserted + 1] = text
		end,
		copy = function(text)
			copied[#copied + 1] = text
		end,
		refresh = function()
			refreshed += 1
		end,
		pick_date = function(spec, callback)
			picker = { spec = spec, callback = callback }
		end,
		sheet = function(spec, handler)
			local handle = { spec = spec }
			handle.close = function(self)
				self.closed = true
			end
			sheets[#sheets + 1] = handle
			sheet_handler = handler
			return handle
		end,
	},
}

local timestamps = require("lib.timestamps")
local offset = timestamps.offset_ms(NOW)
assert(offset == HOUR, $"offset {offset}")

local tonight = timestamps.clock_time("19:00", NOW, offset)
assert(tonight == CHRISTMAS_EVE_18_UTC, $"19:00 local is {tonight}")
assert(timestamps.clock_time("7:00 PM", NOW, offset) == CHRISTMAS_EVE_18_UTC)
assert(timestamps.clock_time("16:00", NOW, offset) == CHRISTMAS_EVE_18_UTC - 3 * HOUR + 24 * HOUR)
assert(timestamps.clock_time("12:00 AM", NOW, offset) == CHRISTMAS_EVE_18_UTC + 5 * HOUR)
assert(timestamps.clock_time("13:00 PM", NOW, offset) == nil)
assert(timestamps.clock_time("17:75", NOW, offset) == nil)
assert(timestamps.clock_time("soon", NOW, offset) == nil)

assert(timestamps.parse("2026-12-24 19:00", NOW, offset) == CHRISTMAS_EVE_18_UTC)
assert(timestamps.parse("2026-12-24T19:00:30", NOW, offset) == CHRISTMAS_EVE_18_UTC + 30000)
assert(timestamps.parse("2026-12-25", NOW, offset) == CHRISTMAS_EVE_18_UTC + 5 * HOUR)
assert(timestamps.parse("2026-13-01", NOW, offset) == nil)

assert(timestamps.markup(CHRISTMAS_EVE_18_UTC, "R") == "<t:1798135200:R>")
assert(
	timestamps.replace_times("meet at `19:00`, not `later` or 19:00", NOW, offset)
		== "meet at <t:1798135200:t>, not `later` or 19:00"
)

local function preview(style, locale)
	return timestamps.preview(CHRISTMAS_EVE_18_UTC, style, NOW, offset, locale)
end
assert(preview("R") == "in 2 hours", preview("R"))
assert(preview("t") == "19:00")
assert(preview("T") == "19:00:00")
assert(preview("t", "en-US") == "7:00 PM")
assert(preview("d") == "24/12/2026")
assert(preview("d", "en-US") == "12/24/2026")
assert(preview("D") == "24 December 2026")
assert(preview("f", "en-US") == "December 24, 2026 7:00 PM")
assert(preview("F") == "Thursday, 24 December 2026 19:00", preview("F"))
assert(timestamps.relative(-3 * 24 * 3600) == "3 days ago")
assert(timestamps.relative(60) == "in 1 minute")

dofile(arg[1])

assert(transform("at `19:00`") == "at <t:1798135200:t>")
assert(transform("no times") == nil)
values.replace = false
assert(transform("at `19:00`") == nil)
values.replace = nil

local sent = command.execute({ time = "19:00", style = "R" })
assert(sent.send.content == "<t:1798135200:R>")
assert(command.execute({ time = "2026-12-24 19:00" }).send.content == "<t:1798135200:f>")
assert(command.execute({ time = "whenever" }) == "NOT_A_TIME:whenever")
assert(command.execute({ time = "19:00", style = "x" }) == "NOT_A_STYLE:x")

local button = insert_build()
assert(button.action == "pick" and button.children[1].icon == "res://ic_mana_clock")
values.pickerButton = false
assert(insert_build() == nil)
values.pickerButton = nil

insert_action({ channel_id = "5" })
assert(picker.spec.mode == "datetime" and picker.spec.initial == NOW)
picker.callback(nil)
assert(#sheets == 0)
picker.callback(CHRISTMAS_EVE_18_UTC + 42000)
assert(#sheets == 1)
local rows = sheets[1].spec.items
assert(rows[2].action == "insert:R" and rows[2].items[1].items[2].text == "NAME_RELATIVE · <t:1798135200:R>")
assert(rows[8].items[1].items[1].text == "Thursday, 24 December 2026 19:00")

sheet_handler("copy:F")
assert(copied[1] == "<t:1798135200:F>" and toasts[1].content == "COPIED")
sheet_handler("insert:t")
assert(inserted[1] == "<t:1798135200:t> " and sheets[1].closed)

picker.callback(CHRISTMAS_EVE_18_UTC)
sheet_handler("change")
assert(sheets[2].closed and picker.spec.initial == CHRISTMAS_EVE_18_UTC)
