local interceptor, inserter, presser, composer, dispatched = nil, nil, nil, "", nil
local sticker_reply, on_pick
local delayed = {}
astral = {
	log = function() end,
	events = {
		on = function(event, fn)
			assert(event == astral.Event.StickerPick)
			on_pick = fn
		end,
	},
	net = {
		intercept = function(spec)
			interceptor = spec
		end,
	},
	base64 = {
		decode = function(text)
			return text
		end,
	},
	json = {
		decode = function(text)
			if text == "picker" then
				return { content = "", nonce = "5", sticker_ids = { "77" } }
			elseif text == "picker_without_context" then
				return { content = "", nonce = 7, sticker_ids = { "78" } }
			elseif text == "typed" then
				return { content = "\u{200B}hi", nonce = "6" }
			elseif text == '{"format_type":4}' then
				return { format_type = 4 }
			end
			return nil
		end,
		encode = function(value)
			return "content=" .. tostring(value.content) .. ";stickers=" .. table.concat(value.sticker_ids or {}, ",")
		end,
		array = function()
			return {}
		end,
	},
	discord = {
		request = function(_, fn)
			sticker_reply = fn
		end,
	},
	time = {
		after = function(delay, fn)
			if delay == 0 then
				fn()
			else
				delayed[#delayed + 1] = fn
			end
		end,
	},
	gateway = {
		dispatch = function(kind, data)
			dispatched = { kind = kind, data = data }
		end,
	},
	ui = {
		composer_text = function()
			return composer
		end,
		insert_text = function(text, options)
			composer = (options and options.replace) and text or composer .. text
		end,
		focus_composer = function() end,
		refresh = function() end,
		insert = function(selector, build, press)
			inserter = { selector = selector, build = build }
			presser = press
		end,
	},
}
dofile(arg[1])

assert(inserter.selector.id == "composer-floating")
local answer = interceptor.request({
	id = 1,
	path = "/api/v9/channels/9/messages",
	headers = {},
	body = "picker",
})
assert(answer.status == 204 and answer.body == nil and dispatched == nil)
assert(composer == "")
assert(#delayed == 2)
delayed[1]()
delayed[2]()
assert(dispatched.data.id == "5")
assert(composer == "\u{200B}")
local preview = inserter.build({ channel_id = "9" })
assert(preview.justify == astral.Justify.End and preview.children[1].action == "remove_1")
assert(preview.absolute and preview.margin[1] == 0 and preview.margin[2] == -64)
local frame = preview.children[1]
assert(frame.width == 80 and frame.radius == 12)
local sticker = frame.children[1].children[1]
assert(sticker.width == 76 and sticker.icon:find("/stickers/77.webp", 1, true))
sticker_reply({ ok = true, body = '{"format_type":4}' })
sticker = inserter.build({ channel_id = "9" }).children[1].children[1].children[1]
assert(sticker.animated and sticker.icon:find("/stickers/77.gif", 1, true))

local rewritten = interceptor.request({ id = 2, path = "/api/v9/channels/9/messages", headers = {}, body = "typed" })
assert(rewritten.body == "content=hi;stickers=77")
assert(inserter.build({ channel_id = "9" }) == nil)
composer = ""
interceptor.response({ id = 2 }, { status = 500 })
assert(#inserter.build({ channel_id = "9" }).children == 1)
delayed[#delayed]()
assert(composer == "\u{200B}")

presser({ channel_id = "9" }, "remove_1")
assert(inserter.build({ channel_id = "9" }) == nil and composer == "")

local fallback = interceptor.request({
	id = 3,
	path = "/api/v9/channels/9/messages",
	headers = {},
	body = "picker_without_context",
})
assert(fallback.status == 204 and fallback.body == nil)
delayed[#delayed]()
assert(dispatched.data.id == "7")
assert(#inserter.build({ channel_id = "9" }).children == 1)
composer = "existing text"
assert(on_pick({ channel_id = "10", sticker_id = "79" }))
delayed[#delayed]()
assert(composer == "existing text")
assert(
	inserter.build({ channel_id = "10" }).children[1].children[1].children[1].icon:find("/stickers/79.webp", 1, true)
)
print("sticker-preview ok")
