local interceptor, inserted, dispatched, pick, focused
local insertions = 0
local timers = {}
astral = {
	log = function() end,
	events = {
		on = function(_, callback)
			pick = callback
		end,
	},
	net = {
		intercept = function(spec)
			interceptor = spec
		end,
	},
	base64 = {
		decode = function(text)
			return text == "gif" and '{"location":"gif_reply"}' or (text and "{}" or nil)
		end,
	},
	json = {
		decode = function(text)
			if text == '{"location":"gif_reply"}' then
				return { location = "gif_reply" }
			elseif text == "{}" then
				return {}
			elseif text == "body" then
				return { content = "https://klipy.com/gifs/a", nonce = "77" }
			elseif text == "reply_body" then
				return {
					content = "https://klipy.com/gifs/reply",
					nonce = "78",
					message_reference = { channel_id = "5", message_id = "6", guild_id = "7" },
					allowed_mentions = { replied_user = false },
				}
			elseif text == "missing_link" then
				return { nonce = "79" }
			end
			return nil
		end,
	},
	ui = {
		focus_composer = function()
			focused = true
		end,
		insert_text = function(text)
			inserted = text
			insertions = insertions + 1
		end,
	},
	time = {
		now_ms = function()
			return 1000
		end,
		after = function(delay, fn)
			if delay == 0 then
				fn()
			else
				timers[#timers + 1] = { delay = delay, run = fn }
			end
		end,
	},
	discord = {
		raw_message = function(channel_id, message_id)
			assert(channel_id == "5" and message_id == "6")
			return { id = message_id, channel_id = channel_id, content = "quoted message" }
		end,
		channel_guild = function(channel_id)
			assert(channel_id == "5")
			return "7"
		end,
	},
	gateway = {
		dispatch = function(kind, data)
			dispatched = { kind = kind, data = data }
		end,
	},
}
dofile(arg[1])
assert(pick({ channel_id = "5", url = "https://klipy.com/gifs/a" }))
assert(inserted == "https://klipy.com/gifs/a " and focused)
assert(dispatched == nil and #timers == 0)

assert(interceptor.request({ path = "/api/v9/channels/5/messages", headers = {}, body = "body" }) == nil)
assert(interceptor.request({
	path = "/api/v9/channels/5/messages",
	headers = { ["x-context-properties"] = "x" },
	body = "body",
}) == nil)
local answer = interceptor.request({
	path = "/api/v9/channels/5/messages",
	headers = { ["X-Context-Properties"] = "gif" },
	body = "body",
})
assert(answer.status == 204 and answer.body == nil)
assert(insertions == 1 and inserted == "https://klipy.com/gifs/a ")
assert(dispatched == nil and #timers == 3 and timers[1].delay == 150 and timers[3].delay == 5000)
for _, timer in ipairs(timers) do
	timer.run()
	assert(dispatched.kind == "MESSAGE_DELETE" and dispatched.data.id == "77" and dispatched.data.channel_id == "5")
end
timers = {}
local reply = interceptor.request({
	path = "/api/v9/channels/5/messages",
	headers = { ["X-Context-Properties"] = "gif" },
	body = "reply_body",
})
assert(reply.status == 204 and reply.body == nil and inserted == "https://klipy.com/gifs/reply ")
assert(#timers == 4 and timers[1].delay == 200)
timers[2].run()
assert(dispatched.kind == "MESSAGE_DELETE" and dispatched.data.id == "78")
timers[1].run()
assert(dispatched.kind == "CREATE_PENDING_REPLY")
assert(dispatched.data.channel.id == "5" and dispatched.data.channel.guild_id == "7")
assert(dispatched.data.message.id == "6")
assert(dispatched.data.shouldMention == false and dispatched.data.showMentionToggle == true)
local previous_inserted = inserted
local missing = interceptor.request({
	path = "/api/v9/channels/5/messages",
	headers = { ["X-Context-Properties"] = "gif" },
	body = "missing_link",
})
assert(missing.status == 204 and missing.body == nil and inserted == previous_inserted)
assert(timers[5].delay == 150)
timers[5].run()
assert(dispatched.kind == "MESSAGE_DELETE" and dispatched.data.id == "79" and dispatched.data.channel_id == "5")
assert(pick({ channel_id = "5" }) and inserted == previous_inserted)
print("gif-paste ok")
