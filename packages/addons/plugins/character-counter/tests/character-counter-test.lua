local composer, build, gateway, change
local timers, refreshes = {}, 0
local composer_text = ""
local values = {}
astral = {
	i18n = {
		t = function(key)
			return key
		end,
	},
	settings = {
		values = values,
		section = function()
			return {
				switch = function(_, key, _, default)
					values[key] = default
				end,
			}
		end,
		on_change = function(_, fn)
			change = fn
		end,
	},
	time = {
		after = function(_, fn)
			timers[#timers + 1] = fn
		end,
	},
	ui = {
		composer = function(fn)
			composer = fn
		end,
		insert = function(_, fn)
			build = fn
		end,
		refresh = function()
			refreshes = refreshes + 1
		end,
		composer_text = function()
			return composer_text
		end,
	},
	events = {
		on = function(_, fn)
			gateway = fn
		end,
	},
	Event = { Gateway = "gateway" },
	discord = {
		me = function()
			return "1"
		end,
		user = function()
			return { premium_type = 0 }
		end,
	},
}
dofile(arg[1])

local function flush()
	local pending = timers
	timers = {}
	for _, fn in ipairs(pending) do
		fn()
	end
end

assert(build() == nil)
composer_text = "hi 👋"
composer("hi 👋")
composer("hi 👋")
assert(#timers == 2)
flush()
assert(refreshes == 1 and #timers == 1)
local row = build()
local pill = row.children[1]
assert(row.absolute and pill.children[1].text == "5/2000")
assert(pill.children[1].color == 0xFFF2F3F5)
composer(string.rep("a", 1200))
assert(build().children[1].children[1].color == 0xFFFEE75C)
gateway({ type = "READY", data = { user = { premium_type = 2 } } })
assert(build().children[1].children[1].text == "1200/4000" and build().children[1].children[1].color == 0xFFF2F3F5)
composer(string.rep("a", 3700))
assert(build().children[1].children[1].color == 0xFFED4245)
values.colorEffects = false
change()
assert(build().children[1].children[1].color == 0xFF5865F2)
composer_text = ""
flush()
assert(build() == nil and refreshes > 1)
print("character-counter ok")
