local requests, toasts, inserts, refreshes = {}, {}, {}, 0
local last = { channel_id = "10", message_id = "20" }

astral = {
	i18n = {
		t = function(key)
			return key
		end,
	},
	ui = {
		last_message = function()
			return last
		end,
		insert = function(_, build, press)
			inserts.build, inserts.press = build, press
		end,
		refresh = function()
			refreshes = refreshes + 1
		end,
	},
	discord = {
		request = function(options, callback)
			requests[#requests + 1] = { options = options, callback = callback }
		end,
	},
	json = {
		decode = function(value)
			return value
		end,
	},
	base64 = {
		decode = function(value)
			return value
		end,
		encode = function(value)
			return value
		end,
	},
	toasts = {
		success = function(text)
			toasts[#toasts + 1] = text
		end,
		error = function(text)
			toasts[#toasts + 1] = text
		end,
	},
	time = {
		now_ms = function()
			return 1000 * 300
		end,
	},
	InsertNodeType = { View = "view", Image = "image" },
	InsertPosition = { Start = "start" },
}
dofile(arg[1])

assert(inserts.build() == nil and #requests == 1)
assert(requests[1].options.path == "/channels/10/messages?around=20&limit=1")
requests[1].callback({
	ok = true,
	body = {
		{
			id = "20",
			attachments = {
				{
					content_type = "image/png",
					url = "https://a/x.png",
					proxy_url = "https://p/x.png",
					width = 2,
					height = 3,
				},
			},
		},
	},
})
assert(refreshes == 1)
local star = inserts.build()
assert(star and star.action == "favorite")

inserts.press()
assert(requests[2].options.path == "/users/@me/settings-proto/2")
requests[2].callback({ ok = true, body = { settings = "OLD" } })
local patch = requests[3].options
assert(patch.method == "PATCH" and patch.body.settings:sub(1, 3) == "OLD")
local appended = patch.body.settings:sub(4)
local expected_favorite = "\8\1" .. "\18\15https://p/x.png" .. "\24\2" .. "\32\3" .. "\40\172\2"
local expected_entry = "\10\15https://a/x.png" .. "\18" .. string.char(#expected_favorite) .. expected_favorite
local expected = "\18" .. string.char(#expected_entry + 2) .. "\10" .. string.char(#expected_entry) .. expected_entry
assert(appended == expected)
requests[3].callback({ ok = true })
assert(toasts[1] == "ADDED")

last = { channel_id = "10", message_id = "21" }
inserts.build()
requests[4].callback({ ok = true, body = { { id = "21", embeds = { { type = "gifv" } } } } })
assert(inserts.build() == nil)

last = { channel_id = "10", message_id = "22" }
inserts.build()
requests[5].callback({
	ok = true,
	body = { { id = "22", embeds = { { type = "rich", image = { url = "https://m/x.gif?ex=1" } } } } },
})
assert(inserts.build() == nil)
print("media-favorites ok")
