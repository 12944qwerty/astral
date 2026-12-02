local decorator, gateway, relabel
local inserts = {}
local values, refreshes = {}, 0
astral = {
	i18n = {
		t = function(key, vars)
			if key == "ONLINE_ON" then
				return "Online on " .. vars.platforms
			end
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
		on_change = function() end,
	},
	time = {
		after = function(_, fn)
			fn()
		end,
	},
	events = {
		on = function(_, fn)
			gateway = fn
		end,
	},
	ui = {
		decorate = function(_, fn)
			decorator = fn
		end,
		relabel = function(_, fn)
			relabel = fn
		end,
		insert = function(selector, fn)
			inserts[#inserts + 1] = { selector = selector, build = fn }
		end,
		refresh = function()
			refreshes = refreshes + 1
		end,
	},
	Event = { Gateway = "gateway" },
	Target = { MessageAuthor = "message.author", ProfileName = "profile.name" },
	InsertNodeType = { Image = "image", View = "view" },
	Align = { Center = "center" },
}
astral.Pill = function(text, options)
	return {
		text = text,
		icon = options.icon,
		tint = options.tint,
		trailing = function(self)
			self.after = true
			return self
		end,
	}
end
dofile(arg[1])

assert(#inserts == 3)
assert(#decorator({ user_id = "1" }) == 0)
gateway({
	type = "READY",
	data = {
		user = { id = "9" },
		sessions = { { client_info = { client = "mobile" }, status = "idle" } },
	},
})
gateway({
	type = "READY_SUPPLEMENTAL",
	data = {
		merged_presences = {
			friends = { { user_id = "1", client_status = { desktop = "online", web = "dnd" } } },
			guilds = { { { user_id = "2", client_status = { vr = "idle", mobile = "offline" } } } },
		},
	},
})
local pills = decorator({ user_id = "1" })
assert(#pills == 2 and pills[1].icon == "assets/desktop.png" and pills[1].tint == 0xFF23A55A and pills[1].after)
assert(
	pills[2].icon == "assets/web.png" and pills[2].tint == 0xFFF23F43 and pills[1].text == "Online on PLATFORM_DESKTOP"
)
assert(#decorator({ user_id = "2" }) == 1 and decorator({ user_id = "2" })[1].icon == "assets/vr.png")
assert(decorator({ user_id = "9" })[1].icon == "assets/mobile.png")
gateway({ type = "PRESENCE_UPDATE", data = { user = { id = "1" }, client_status = { mobile = "online" } } })
assert(#decorator({ user_id = "1" }) == 1 and decorator({ user_id = "1" })[1].icon == "assets/mobile.png")
local member = inserts[2].build({ key = "1" })
assert(#member == 1 and member[1].icon == "assets/mobile.png" and member[1].color == 0xFF23A55A)
assert(inserts[2].build({ key = "nobody" }) == nil)
local profile = inserts[1]
assert(profile.selector.id == "Avatar" and profile.build({}) == nil)
relabel({ user_id = "1" })
assert(profile.build({}).children[1].icon == "assets/mobile.png")
values.messages = false
assert(decorator({ user_id = "1" }) == nil)
values.memberList = false
assert(inserts[2].build({ key = "1" }) == nil)
print("platform-indicators ok")
