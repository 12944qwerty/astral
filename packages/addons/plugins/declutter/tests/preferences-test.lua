package.path = arg[1]:match("^(.*)/[^/]+$") .. "/?.lua;" .. package.path
local calls = {}
astral = {
	protobuf = {
		set_bool_path = function(text, path)
			calls[#calls + 1] = table.concat(path, ".")
			if path[1] == 3 then
				return text .. "guild", true, true
			end
			return text, false, false
		end,
	},
}
local preferences = require("lib.preferences")
assert(preferences.personal_theme("proto") == "protoguild" .. string.char(106, 2, 112, 1))
assert(calls[1] == "3.1.2.13" and calls[2] == "13.14")
calls = {}
astral.protobuf.set_bool_path = function()
	return nil, false, false
end
assert(preferences.personal_theme("malformed") == nil)
calls = {}
local created
astral.protobuf.set_bool_path = function(text, path, options)
	calls[#calls + 1] = table.concat(path, ".")
	created = options and options.create
	if path[1] == 13 and path[2] == 10 then
		return text .. "cards", true, true
	end
	return text, false, true
end
assert(preferences.apply("proto", { cards = true }) == "protocards" and created)
assert(preferences.apply("proto", { themes = false, cards = false }) == nil)
print("preferences ok")
