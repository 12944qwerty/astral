local decorator, gateway, relabel
local inserts = {}
local values, refreshes = {}, 0
astral = {
	i18n = {
		t = function(key, vars)
			if key == "ONLINE_ON" then
				return $"Online on {vars.platforms}"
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
			refreshes += 1
		end,
	},
	Event = { Gateway = "gateway" },
	Shape = { Text = "text" },
	Target = { MessageAuthor = "message.author", ProfileName = "profile.name" },
	InsertNodeType = { Image = "image", View = "view" },
	Align = { Center = "center" },
}
astral.Pill = function(text, options)
	return {
		text = text,
		icon = options and options.icon,
		tint = options and options.tint,
		shaped = function(self, shape)
			self.shape = shape
			return self
		end,
	}
end
dofile(arg[1])

assert(#inserts == 3)
assert(decorator({ user_id = "1" }) == nil)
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
local pill = decorator({ user_id = "1" })
assert(pill.text == "• PLATFORM_DESKTOPLIST_SEPARATORPLATFORM_WEB" and pill.shape == "text")
assert(decorator({ user_id = "2" }).text == "• PLATFORM_VR")
assert(decorator({ user_id = "9" }).text == "• PLATFORM_MOBILE")
gateway({ type = "PRESENCE_UPDATE", data = { user = { id = "1" }, client_status = { mobile = "online" } } })
assert(decorator({ user_id = "1" }).text == "• PLATFORM_MOBILE")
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
assert(values.colorMobileIndicator == false)
assert(gateway({ type = "PRESENCE_UPDATE", data = { user = { id = "5" }, client_status = { mobile = "idle" } } }) == nil)
values.colorMobileIndicator = true
local colored = gateway({ type = "PRESENCE_UPDATE", data = { user = { id = "5" }, status = "idle", client_status = { mobile = "idle" } } })
assert(colored.client_status.mobile == "online" and colored.status == "idle")
assert(gateway({ type = "PRESENCE_UPDATE", data = { user = { id = "6" }, client_status = { mobile = "dnd", desktop = "online" } } }) == nil)
local merged = gateway({ type = "READY_SUPPLEMENTAL", data = { merged_presences = { friends = { { user_id = "7", client_status = { mobile = "dnd" } } }, guilds = {} } } })
assert(merged.merged_presences.friends[1].client_status.mobile == "online")
values.colorMobileIndicator = false
print("platform-indicators ok")
