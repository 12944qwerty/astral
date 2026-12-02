local build, press, opened
local scheduled, refreshes = {}, 0
local messages = {
	["10"] = { content = "look https://discord.com/channels/1/2/3 and https://discord.com/channels/@me/4/5" },
}
local requests = {}
local IMAGE_EMBED = "image"
local raw = {
	["3"] = {
		id = "3",
		content = "linked text <:wave:42> <@77>",
		author = {
			id = "77",
			global_name = "Ada",
			avatar = "abc",
			primary_guild = { identity_enabled = true, tag = "ADA", badge = "b1", identity_guild_id = "1" },
		},
		attachments = {
			{ content_type = "image/png", url = "https://cdn.discordapp.com/a.png", width = 480, height = 240 },
			{ content_type = "video/mp4", url = "https://cdn.discordapp.com/v.mp4", width = 1280, height = 720 },
			{ content_type = "application/zip", url = "https://cdn.discordapp.com/f.zip", filename = "f.zip" },
		},
		embeds = {
			{ type = "gifv", video = { proxy_url = "https://media.discordapp.net/g.mp4", width = 200, height = 200 } },
			{
				type = IMAGE_EMBED,
				thumbnail = { proxy_url = "https://media.discordapp.net/i.png", width = 100, height = 50 },
			},
		},
	},
}
astral = {
	log = function() end,
	i18n = {
		t = function(key)
			return key
		end,
	},
	time = {
		iso = function(_, options)
			return options and options.local_time and "2026-11-25 16:32" or "2026-11-25 15:32 UTC"
		end,
		after = function(_, fn)
			scheduled[#scheduled + 1] = fn
		end,
	},
	snowflake = {
		timestamp = function()
			return 0
		end,
	},
	discord = {
		guild = function(id)
			return id == "1"
					and {
						id = "1",
						roles = {
							["5"] = { colors = { primary_color = 0x00FF00 }, position = 2 },
							["6"] = { colors = { primary_color = 0xFF0000 }, position = 1 },
						},
					}
				or nil
		end,
		member = function(guild, user)
			return guild == "1" and user == "77" and { roles = { "6", "5" } } or nil
		end,
		user = function(id)
			return id == "77" and { global_name = "Ada" } or nil
		end,
		message = function(_, id)
			return messages[id]
		end,
		raw_message = function(_, id)
			return raw[id]
		end,
		request = function(options, fn)
			requests[#requests + 1] = { options = options, fn = fn }
		end,
	},
	json = {
		decode = function(text)
			return text == "fetched"
					and { { id = "5", content = "fetched text", author = { id = "8", username = "bo" } } }
				or nil
		end,
	},
	ui = {
		insert = function(_, fn, on_press)
			build, press = fn, on_press
		end,
		open_channel = function(channel, message)
			opened = channel .. "/" .. message
		end,
		refresh = function()
			refreshes = refreshes + 1
		end,
	},
}
dofile(arg[1])
local cards = build({ message_id = "10", channel_id = "9" })
assert(#cards == 1 and cards[1].action == "2:3")
local avatar, column = cards[1].children[1], cards[1].children[2]
assert(avatar.icon == "https://cdn.discordapp.com/avatars/77/abc.png?size=80" and avatar.radius == 20)
local header = column.children[1].children
assert(header[1].text == "Ada" and header[1].color == 0xFF00FF00)
assert(header[2].children[2].text == "ADA")
assert(header[2].children[1].icon == "https://cdn.discordapp.com/guild-tag-badges/1/b1.png?size=32")
assert(header[3].text == "2026-11-25 16:32")
assert(column.children[2].text == "linked text <:wave:42> @Ada")
assert(cards[1].align == astral.Align.Start)
local image = column.children[3]
assert(image.type == astral.InsertNodeType.Image and image.width == 240 and image.height == 120 and image.animated)
local video = column.children[4]
assert(video.type == astral.InsertNodeType.Player and video.muted and video.width == 240 and video.height == 135)
assert(column.children[5].children[1].text == "f.zip")
assert(column.children[6].uri == "https://media.discordapp.net/g.mp4" and #column.children == 6)
raw["3"].attachments = {}
raw["3"].sticker_items = { { id = "749054660769218631", format_type = 3 }, { id = "12", format_type = 1 } }
local embeds_only = build({ message_id = "10", channel_id = "9" })[1].children[2].children
assert(embeds_only[3].uri == "https://cdn.discordapp.com/stickers/749054660769218631.json")
assert(embeds_only[4].icon == "https://media.discordapp.net/stickers/12.png?size=160" and embeds_only[4].animated)
assert(embeds_only[6].icon == "https://media.discordapp.net/i.png" and embeds_only[6].width == 100)
assert(#requests == 1 and requests[1].options.path == "/channels/4/messages?around=5&limit=1")
assert(#build({ message_id = "10", channel_id = "9" }) == 1 and #requests == 1)
requests[1].fn({ ok = true, body = "fetched" })
local both = build({ message_id = "10", channel_id = "9" })
assert(#both == 2 and both[2].children[2].children[2].text == "fetched text")
press({}, cards[1].action)
assert(opened == "2/3")
assert(build({ message_id = "99", channel_id = "9" }) == nil)
assert(#scheduled == 1)
table.remove(scheduled, 1)()
refreshes = 0
for _ = 1, 6 do
	for index = 1, 100 do
		assert(build({ message_id = "missing-" .. index, channel_id = "9" }) == nil)
	end
	assert(#scheduled == 1)
	table.remove(scheduled, 1)()
end
assert(#scheduled == 0 and refreshes == 6)
print("message-link-embeds ok")
