local registered = {}
astral = {
	settings = {
		switch = |_, _, default| -> default,
		choice = |_, _, _, default| -> default,
		set = function(key, value)
			registered.stored = { key, value }
		end,
	},
	ui = {
		message_background = function(decorator)
			registered.message_background = decorator
		end,
		decorate = function(target, decorator)
			registered[target] = decorator
		end,
		relabel = function(target, relabeler)
			registered[target] = relabeler
		end,
	},
	discord = {
		permission = { KICK_MEMBERS = 2, BAN_MEMBERS = 4, ADMINISTRATOR = 8 },
		message = |channel, message| -> { id = message, channel_id = channel, author = { bot = true } },
	},
}
dofile(arg[1])

local Color, Pill, Permission = astral.Color, astral.Pill, astral.Permission

assert(Permission.ADMINISTRATOR == 8)
assert(astral.discord.permission == nil)
assert(not pcall(|| -> Permission.MISSING))
assert(not pcall(function()
	Permission.ADMINISTRATOR = 1
end))
assert(astral.permissions.any(4, Permission.KICK_MEMBERS, Permission.BAN_MEMBERS))
assert(not astral.permissions.all(4, Permission.KICK_MEMBERS, Permission.BAN_MEMBERS))
assert(astral.permissions.all(6, Permission.KICK_MEMBERS, Permission.BAN_MEMBERS))
assert(not astral.permissions.any(nil, Permission.ADMINISTRATOR))

assert(Color.hex("#5865F2").value == 0xFF5865F2)
assert(Color.hex("fff").value == 0xFFFFFFFF)
assert(Color.hex("#805865F2").value == 0x805865F2)
assert(not pcall(Color.hex, "nope"))
assert(Color.rgb(88, 101, 242) == Color.Blurple)
assert(Color.from(0x2D7FD0):opaque().value == 0xFF2D7FD0)
assert(Color.contrasting({ Color.White }) == Color.Black)
assert(Color.contrasting({ Color.Black }) == Color.White)
assert(tostring(Color.Blurple) == "Color(#FF5865F2)")

local single = Pill("Mod"):color("#4E7FFF"):build()
assert(single.text == "Mod" and single.color == 0xFF4E7FFF and single.shape == "pill" and single.colors == nil)
assert(single.text_color == 0xFF000000 or single.text_color == 0xFFFFFFFF)
local gradient = Pill("Holo", { colors = { 0xFFA9C9FF, 0xFFFFBBEC } }):shaped(astral.Shape.Op):build()
assert(gradient.shape == "op" and #gradient.colors == 2)
assert(Pill("Plain"):build().color == Color.Blurple.value)

local changed
astral.settings.on_change("enabled", function(value)
	changed = value
end)
local section = astral.settings.section("General")
assert(section:switch("enabled", "Enabled", true) == true)
assert(astral.settings.values.enabled == true)
astral.on_setting("enabled", false)
assert(astral.settings.values.enabled == false and changed == false)
astral.settings.set("enabled", true)
assert(registered.stored[1] == "enabled" and registered.stored[2] == true)
assert(astral.settings.values.enabled == true and changed == true)

astral.ui.decorate(astral.Target.MessageAuthor, |node| -> { Pill(node:is_bot() and "Bot" or "User"), { text = "Raw", color = 0xFF000000 } })
local pills = registered["message.author"]({ channel_id = "c", message_id = "m", user_id = "u" })
assert(#pills == 2 and pills[1].text == "Bot" and pills[2].text_color == 0xFFFFFFFF)

astral.ui.message_background(function(node)
	assert(node.message_id == "m" and node.author_id == "u" and node.channel_id == "c")
	return { color = "#805865F2", radius = 12 }
end)
local background = registered.message_background({ message_id = "m", author_id = "u", channel_id = "c" })
assert(background.color == 0x805865F2 and background.radius == 12)

local Animal = astral.class("Animal")
function Animal:init(name)
	self.name = name
end
function Animal:describe()
	return self.name
end
local Dog = astral.class("Dog", Animal)
local dog = Dog("Rex")
assert(Dog.is(dog) and Animal.is(dog) and tostring(dog) == "Dog(Rex)")

assert(type(astral.state) == "table" and next(astral.state) == nil)

assert(astral.snowflake.timestamp("175928847299117063") == 1462015105796)
assert(astral.snowflake.timestamp("nope") == nil)
assert(astral.snowflake.from_time(1462015105796) == "175928847298985984")
assert(astral.snowflake.from_time(0) == nil)
assert(astral.snowflake.is_valid("175928847299117063") and not astral.snowflake.is_valid("17x"))
assert(astral.snowflake.compare("2", "10") == -1 and astral.snowflake.compare("10", "10") == 0)
assert(astral.snowflake.compare("a", "1") == nil)

assert(astral.base64.encode("hi!?") == "aGkhPw==")
assert(astral.base64.decode("eyJsb2NhdGlvbiI6ImdpZl9yZXBseSJ9") == '{"location":"gif_reply"}')
assert(astral.base64.decode(astral.base64.encode("\0\255ab")) == "\0\255ab")
assert(astral.base64.decode("**") == nil)

local pending = {}
astral.time = astral.time or {}
astral.time.after = function(_, callback)
	pending[#pending + 1] = callback
end
local order = {}
local task = astral.async(function(label)
	order[#order + 1] = label
	local immediate = astral.await(function(value, done)
		done(value * 2)
	end, 21)
	order[#order + 1] = immediate
	astral.sleep(10)
	order[#order + 1] = "slept"
	local first, second = astral.await(function(done)
		pending[#pending + 1] = function()
			done("a", "b")
		end
	end)
	order[#order + 1] = first .. second
end, "start")
assert(#order == 2 and order[1] == "start" and order[2] == 42)
pending[1]()
assert(order[3] == "slept")
pending[2]()
assert(order[4] == "ab" and coroutine.status(task) == "dead")
assert(not pcall(astral.await, function() end))

native = native or {}
local opened
astral.ui.sheet = function(spec, handler)
	opened = { spec = spec, handler = handler, updates = {} }
	return {
		update = function(_, next_spec)
			opened.updates[#opened.updates + 1] = next_spec
		end,
		close = function()
			opened.closed = true
		end,
	}
end
local b = astral.ui.build
local counter = astral.ui.mount(function(state)
	local rows = {}
	for index = 1, state.count do
		rows[#rows + 1] = b.text($"item {index}")
	end
	return {
		title = $"Count {state.count}",
		items = { b.heading("Items"), rows, state.count > 1 and b.divider(), b.row({ b.text("a"), { b.text("b") } }) },
		footer = { b.button("Add", "add"), b.input("rename", { placeholder = "Name" }) },
	}
end, { count = 1 }, {
	add = |state| -> { count = state.count + 1 },
	pick = function(_, _, argument, view)
		view.picked = argument
	end,
	rename = |_, value| -> { name = value },
})
assert(opened.spec.title == "Count 1" and #opened.spec.items == 3)
assert(opened.spec.items[2].type == "text" and opened.spec.items[3].type == "row")
assert(#opened.spec.items[3].items == 2 and opened.spec.footer[1].buttons[1].action == "add")
opened.handler("add", "")
assert(opened.updates[1].title == "Count 2" and #opened.updates[1].items == 5)
opened.handler("pick:7", "")
assert(counter.picked == "7")
opened.handler("rename", "Hi")
assert(counter.state.name == "Hi")
counter.close()
assert(opened.closed)

local unread = astral.signal(2)
local heard = {}
local stop_hearing = unread:subscribe(|value| -> table.insert(heard, value))
astral.ui.mount(|| -> { title = $"Unread {unread:get()}", items = {} })
assert(opened.spec.title == "Unread 2")
unread:set(5)
assert(opened.updates[1].title == "Unread 5" and heard[1] == 5)
unread:set(5)
assert(#opened.updates == 1)
unread:update(|value| -> value + 1)
assert(opened.updates[2].title == "Unread 6")
stop_hearing()
opened.handler("closed", "")
unread:set(7)
assert(#opened.updates == 2 and #heard == 2)

local felt, timers = {}, {}
astral.ui.haptic = function(strength)
	felt[#felt + 1] = strength
end
astral.time.after = function(delay, callback)
	timers[#timers + 1] = { delay = delay, run = callback }
end
astral.ui.haptic_pattern({ "light", 80, "medium", 40, "heavy" })
assert(#felt == 1 and felt[1] == "light")
assert(#timers == 2 and timers[1].delay == 80 and timers[2].delay == 120)
timers[1].run()
timers[2].run()
assert(felt[2] == "medium" and felt[3] == "heavy")

print("prelude ok")
