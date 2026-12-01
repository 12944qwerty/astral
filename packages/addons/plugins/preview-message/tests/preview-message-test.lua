local build, press, gateway, watch, opened, selector
local timers = {}
local folder = arg[1]:match("(.*/)") or "./"
package.path = folder .. "?.lua;" .. package.path
local text = "hello **world** :wave: https://cdn.discordapp.com/attachments/1/2/photo.png "
	.. "https://cdn.discordapp.com/attachments/1/3/loop.gif?size=96 "
	.. "https://cdn.discordapp.com/attachments/1/4/clip.mp4?ex=1 "
	.. "https://cdn.discordapp.com/attachments/1/5/document.pdf"
local preview_text = text
astral = {
	log = function() end,
	SheetItemType = { Text = "text", Image = "image", Video = "video", Attachment = "attachment", Message = "message" },
	SheetAlign = { Top = "top", Center = "center" },
	SheetColor = { Muted = "muted" },
	i18n = {
		t = function(key)
			return key
		end,
	},
	events = {
		on = function(_, fn)
			gateway = fn
		end,
	},
	discord = {
		me = function()
			return nil
		end,
		channel_guild = function(channel)
			return channel == "31" and "32" or nil
		end,
		guild = function(id)
			assert(id == "32")
			return {
				roles = {
					["33"] = { position = 3, color = 0x010203 },
					["34"] = { position = 7, colors = { primary_color = 0xDDAAFF } },
					["35"] = { position = 8, color = 0 },
				},
			}
		end,
		member = function(guild, id)
			assert(guild == "32" and id == "1")
			return { nick = "Server name", roles = { "33", "35", "34" } }
		end,
		user = function(id)
			return {
				id = id,
				username = "me",
				avatar_decoration_data = { asset = "frame" },
				primary_guild = { identity_enabled = true, tag = "ADA", badge = "badge", identity_guild_id = "32" },
			}
		end,
		emoji_named = function(name, guild)
			assert(name == "wave" and guild == "32")
			return { id = "42", animated = true }
		end,
	},
	time = {
		after = function(_, fn)
			timers[#timers + 1] = fn
		end,
	},
	ui = {
		composer = function(fn)
			watch = fn
		end,
		refresh = function() end,
		composer_text = function()
			return text
		end,
		sheet = function(spec)
			opened = spec
			return { close = function() end }
		end,
		insert = function(target, fn, on_press)
			selector, build, press = target, fn, on_press
		end,
	},
}
dofile(arg[1])

assert(selector.id == "composer.expressions" and selector.path == "^")
local button = build()
assert(button and button.width == 32 and button.action == "preview")
text = "   "
assert(build() == nil)
text = preview_text
watch(text, { channel_id = "31", guild_id = "32" })
gateway({ type = "READY", data = { user = { id = "1" } } })
press({ channel_id = "31" })
assert(opened and opened.title == "MESSAGE_PREVIEW")
local row = opened.items[1]
assert(row.type == astral.SheetItemType.Message)
assert(row.author.name == "Server name" and row.author.color == 0xDDAAFF)
assert(row.author.avatar_url == "https://cdn.discordapp.com/embed/avatars/0.png")
assert(
	row.author.decoration_url
		== "https://cdn.discordapp.com/avatar-decoration-presets/frame.png?size=96&passthrough=true"
)
assert(row.author.guild_badge_url == "https://cdn.discordapp.com/guild-tag-badges/32/badge.png?size=32")
assert(row.author.guild_tag == "ADA")
assert(row.content == text)
local bold, emoji = false, false
for _, run in ipairs(row.runs or {}) do
	bold = bold or run.style == "bold"
	emoji = emoji or (run.style == "image" and run.image == "https://cdn.discordapp.com/emojis/42.gif?size=96")
end
assert(bold and emoji)
assert(
	row.attachments[1].type == astral.SheetItemType.Image
		and row.attachments[1].url == "https://cdn.discordapp.com/attachments/1/2/photo.png"
)
assert(
	row.attachments[2].type == astral.SheetItemType.Image
		and row.attachments[2].url == "https://cdn.discordapp.com/attachments/1/3/loop.gif?size=96"
)
assert(
	row.attachments[3].type == astral.SheetItemType.Video
		and row.attachments[3].url == "https://cdn.discordapp.com/attachments/1/4/clip.mp4?ex=1"
)
assert(row.attachments[4].type == astral.SheetItemType.Attachment and row.attachments[4].filename == "document.pdf")
text = "  "
opened = nil
press({})
assert(opened == nil)
print("preview-message ok")
