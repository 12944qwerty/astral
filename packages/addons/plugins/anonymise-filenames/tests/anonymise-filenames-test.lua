local intercepts = {}
local values = {}
local section = {}
section.switch = function() end
section.choice = function() end
section.text = function() end
astral = {
	log = function() end,
	settings = {
		get = function(key, fallback)
			if values[key] == nil then
				return fallback
			end
			return values[key]
		end,
		section = || -> section,
		option = |value| -> value,
		number = function() end,
	},
	time = {
		now_ms = || -> 1700000000000,
	},
	net = {
		intercept = function(definition)
			intercepts[#intercepts + 1] = definition
		end,
	},
	json = {
		decode = |text| -> load($"return {text}")(),
		encode = |value| -> value,
	},
	i18n = {
		t = |key| -> key,
	},
	InsertNodeType = { View = "view", Text = "text", Image = "image" },
	Align = { Center = "center" },
	Justify = { Center = "center" },
	ui = {
		patch = function(_, fn)
			draft_patch = fn
		end,
		insert = function(_, build, press)
			draft_build, draft_press = build, press
		end,
		refresh = function() end,
	},
}
astral.time.after = function(_, fn)
	fn()
end
dofile(arg[1])
assert(draft_build() == nil)
draft_patch({ key = "1" })
local row = draft_build()
assert(row.action == "toggle" and row.label == "ANONYMISE_FILE_NAME")
assert(row.children[2].children[2].text == "USING_ANONYMOUS_NAME")
local json = { ["content-type"] = "application/json" }
local upload =
	intercepts[1].request({ headers = json, body = '{files = {{filename = "holiday photo.tar.gz", id = "1"}}}' })
local name = upload.body.files[1].filename
assert(#name == 7 + #".tar.gz" and name:sub(-7) == ".tar.gz", name)
local sent = intercepts[2].request({
	headers = json,
	body = '{attachments = {{filename = "holiday photo.tar.gz", id = "1", uploaded_filename = "x/holiday"}}}',
})
assert(sent.body.attachments[1].filename:sub(-7) == ".tar.gz")
values.method = "consistent"
values.name = "  "
local fixed = intercepts[1].request({ headers = json, body = '{files = {{filename = "a.png", id = "2"}}}' })
assert(fixed.body.files[1].filename == "image.png")
values.method = "timestamp"
local stamped = intercepts[1].request({ headers = json, body = '{files = {{filename = "b.jpeg", id = "3"}}}' })
assert(stamped.body.files[1].filename == "1700000000000.jpeg")
values.anonymise = false
assert(intercepts[1].request({ headers = json, body = '{files = {{filename = "c.png", id = "4"}}}' }) == nil)
draft_patch({ key = "1" })
draft_press()
local kept = intercepts[1].request({ headers = json, body = '{files = {{filename = "d.png", id = "5"}}}' })
assert(kept.body.files[1].filename != "d.png")
print("anonymise-filenames ok")
