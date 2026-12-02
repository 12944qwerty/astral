local CHAT, FORUM, GUILD = "1575508340916625595", "1575508341092913212", "1575508337838006282"
local stored, timers, toasts, opened, dispatched, sheets = {}, {}, {}, {}, {}, {}
local intercepts, insert, press, gateway = {}, nil, nil, nil
local roles = { "10" }
local refreshes = 0

astral = {
	i18n = {
		t = function(key, values)
			return values and (key .. ":" .. values.seconds) or key
		end,
	},
	discord = {
		me = function()
			return "1"
		end,
		member = function(guild_id)
			return guild_id == GUILD and { roles = roles } or nil
		end,
		guild = function()
			return { roles = { ["20"] = { hoist = true }, ["10"] = { hoist = false } } }
		end,
		user = function()
			return { username = "adrian", global_name = "adrián", avatar = "abc" }
		end,
	},
	storage = {
		get = function(key)
			return stored[key]
		end,
		set = function(key, value)
			stored[key] = value
		end,
	},
	time = {
		after = function(_, fn)
			timers[#timers + 1] = fn
		end,
		now_ms = function()
			return 1796189047638
		end,
	},
	ui = {
		toast = function(text)
			toasts[#toasts + 1] = text
		end,
		open_channel = function(id)
			opened[#opened + 1] = id
		end,
		sheet = function(spec, handler)
			local sheet = { spec = spec, handler = handler }
			function sheet.update(self, next_spec)
				self.spec = next_spec
			end
			function sheet.close(self)
				self.closed = true
				self.handler("closed")
			end
			sheets[#sheets + 1] = sheet
			return sheet
		end,
		insert = function(_, build, on_press)
			insert, press = build, on_press
		end,
		refresh = function()
			refreshes = refreshes + 1
		end,
	},
	net = {
		intercept = function(spec)
			intercepts[#intercepts + 1] = spec
		end,
	},
	gateway = {
		dispatch = function(kind, data)
			dispatched[#dispatched + 1] = { kind = kind, data = data }
		end,
	},
	json = {
		decode = function(body)
			return body
		end,
		encode = function(value)
			return value
		end,
		array = function()
			return {}
		end,
	},
	events = {
		on = function(_, fn)
			gateway = fn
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

local function footer_button(sheet)
	return sheet.spec.footer[1].buttons[1]
end

local send = intercepts[1].request
assert(send({ path = "/api/v9/channels/2/messages", body = { nonce = "5" } }) == nil)
local refused = send({ path = "/api/v9/channels/" .. CHAT .. "/messages", body = { nonce = "5", content = "help" } })
assert(refused.status == 200 and toasts[1] == "BLOCKED" and #sheets == 1)
assert(refused.body.id == "5" and refused.body.nonce == "5" and refused.body.content == "help")
assert(refused.body.author.id == "1" and refused.body.author.username == "adrian")
assert(refused.body.timestamp == "2026-12-02T05:24:07.638+00:00", refused.body.timestamp)
flush()
assert(#dispatched == 3 and dispatched[3].kind == "MESSAGE_DELETE" and dispatched[3].data.id == "5")

local gate = sheets[1]
assert(gate.spec.title == "TITLE" and footer_button(gate).disabled)
gate.handler("answer:chat")
assert(footer_button(gate).label == "WAIT:10" and footer_button(gate).disabled)
gate.handler("answer:forum")
for _ = 1, 12 do
	flush()
end
assert(footer_button(gate).label == "ACCEPT" and not footer_button(gate).disabled)
gate.handler("accept")
assert(stored.accepted == "1" and gate.closed)
assert(send({ path = "/api/v9/channels/" .. CHAT .. "/messages", body = {} }) == nil)

stored.accepted = nil
local upload = intercepts[2].request
assert(upload({ path = "/api/v9/channels/" .. CHAT .. "/attachments" }).status == 403)
sheets[#sheets]:close()

roles = { "20" }
assert(send({ path = "/api/v9/channels/" .. CHAT .. "/messages", body = {} }) == nil)
assert(insert({ channel_id = CHAT }) == nil)

roles = { "10" }
local before = #sheets
assert(insert({ channel_id = "2" }) == nil)
local shown = insert({ channel_id = CHAT })
assert(shown and shown.children[1].children[1].action == "forum")
flush()
assert(#sheets == before + 1)
insert({ channel_id = CHAT })
flush()
assert(#sheets == before + 1)
press({}, "forum")
assert(opened[1] == FORUM)
press({}, "dismiss")
assert(stored.bannerDismissed and refreshes == 1 and insert({ channel_id = CHAT }) == nil)
assert(gateway({ type = "READY" }) == nil and refreshes == 2)
print("support-gate ok")
