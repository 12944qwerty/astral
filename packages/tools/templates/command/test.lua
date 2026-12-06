local commands = {}
astral = {
	log = function() end,
	discord = { permission = {} },
	settings = {},
	ui = {},
	OptionType = { String = "string" },
	i18n = {
		t = function(key)
			return english[key] or key
		end,
	},
	commands = {
		register = function(command)
			commands[command.name] = command
		end,
	},
}
dofile(arg[2])
dofile(arg[1])

local command = commands["SLUG"]
assert(command and command.description == english.DESCRIPTION, "registers the command")
local reply = command.execute({ text = "hello" }, { channel_id = "1" })
assert(reply.send.content == "HELLO", "sends the text in capitals")
print("SLUG ok")
