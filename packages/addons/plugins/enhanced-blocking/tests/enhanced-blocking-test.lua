local callbacks = {}
local values = {}
local timers, refreshes = {}, 0

astral = {
	settings = {
		values = values,
		section = function()
			return {
				text = function(_, key, _, fallback)
					values[key] = fallback
				end,
				switch = function(_, key, _, fallback)
					values[key] = fallback
				end,
			}
		end,
	},
	events = {
		on = function(event, callback, types)
			callbacks[event] = callback
			callbacks[event .. ".types"] = types
			return 1
		end,
	},
	time = {
		after = function(_, fn)
			timers[#timers + 1] = fn
		end,
	},
	net = {
		intercept = function(spec)
			callbacks.intercept = spec
		end,
	},
	json = {
		decode = function(value)
			return value
		end,
		encode = function(value)
			return value
		end,
		array = function()
			return {}
		end,
	},
	ui = {
		patch = function(selector, patcher)
			assert(selector == "message-row")
			callbacks.patch = patcher
		end,
		refresh = function()
			refreshes = refreshes + 1
		end,
	},
	discord = {
		relationship = function(id)
			return id == "345678901234567890" and "blocked" or nil
		end,
		message = function(_, message_id)
			if message_id == "m1" then
				return { author = { id = "234567890123456789" }, content = "loaded spoiler" }
			end
			if message_id == "m2" then
				return {
					author = { id = "234567890123456789" },
					content = "fine",
					reference = { channel_id = "c", message_id = "m3" },
				}
			end
			if message_id == "m3" then
				return { author = { id = "123456789012345678" }, content = "original" }
			end
			return { author = { id = "234567890123456789" }, content = "fine" }
		end,
	},
}

dofile(arg[1])

local filter = callbacks["message.filter"]
assert(filter)
values.users = " 123456789012345678\ninvalid\n"
values.keywords = "spoiler\nfree nitro"
assert(filter({ author_id = "123456789012345678", content = "hello" }))
assert(filter({ author_id = "234567890123456789", content = "A SPOILER ahead" }))
assert(filter({ author_id = "234567890123456789", content = "join free nitro now" }))
assert(not filter({ author_id = "234567890123456789", content = "ordinary message" }))
assert(filter({
	author_id = "234567890123456789",
	content = "ordinary message",
	referenced_author_id = "123456789012345678",
}))
values.replies = false
assert(not filter({
	author_id = "234567890123456789",
	content = "ordinary message",
	referenced_author_id = "123456789012345678",
}))
assert(not filter({ from_me = true, author_id = "123456789012345678", content = "spoiler" }))
assert(filter({ author_id = "345678901234567890", content = "hello" }))
values.blocked = false
assert(not filter({ author_id = "345678901234567890", content = "hello" }))
assert(filter({ author_id = "234567890123456789", content = "edited spoiler", edited = true }))

local patch = callbacks.patch
assert(patch)
assert(patch({ message_id = "m1", channel_id = "c" }).hidden)
assert(patch({ message_id = "m4", channel_id = "c", author_id = "123456789012345678" }).hidden)
assert(patch({ message_id = "m4", channel_id = "c" }) == nil)
assert(patch({ message_id = "m2", channel_id = "c" }) == nil)
values.replies = true
assert(patch({ message_id = "m2", channel_id = "c" }).hidden)
assert(patch({ channel_id = "c" }) == nil)

values.blocked = true
local fetched = callbacks.intercept.response({}, {
	status = 200,
	body = {
		{ id = "1", author = { id = "345678901234567890" }, content = "hi" },
		{ id = "2", author = { id = "111111111111111111" }, content = "kept" },
	},
})
assert(#fetched.body == 1 and fetched.body[1].id == "2")
assert(callbacks.intercept.response({}, { status = 500, body = {} }) == nil)

local intercept = callbacks.intercept
local base = "https://discord.com/api/v9/channels/1/messages"
assert(intercept.request({ id = 1, url = base .. "?limit=50" }).url == base .. "?limit=100")
assert(intercept.request({ id = 2, url = base .. "?before=9&limit=50" }).url == base .. "?before=9&limit=100")
assert(intercept.request({ id = 3, url = base .. "?after=9&limit=2" }).url == base .. "?after=9&limit=100")
assert(intercept.request({ id = 4, url = base }).url == base .. "?limit=100")
assert(intercept.request({ id = 5, url = base .. "?around=9&limit=50" }) == nil)
assert(intercept.request({ id = 6, url = base .. "?limit=100" }) == nil)

local function page(count)
	local messages = {}
	for index = 1, count do
		messages[index] = { id = tostring(index), author = { id = "111111111111111111" }, content = "kept" }
	end
	messages[2].author.id = "345678901234567890"
	return messages
end
local newest = intercept.response({ id = 1 }, { status = 200, body = page(60) })
assert(#newest.body == 50 and newest.body[1].id == "1" and newest.body[2].id == "3")
local nearest = intercept.response({ id = 3 }, { status = 200, body = page(6) })
assert(#nearest.body == 2 and nearest.body[1].id == "5" and nearest.body[2].id == "6")
assert(intercept.response({ id = 2 }, { status = 200, body = { page(3)[1] } }) == nil)

local gateway = callbacks["gateway"]
assert(gateway and callbacks["gateway.types"][1] == "READY")
assert(gateway({ type = "READY", data = {} }) == nil)
timers[1]()
assert(refreshes == 1)
print("enhanced-blocking ok")
