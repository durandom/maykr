-- One verb of the Mux facade is one run of this script: one process and one
-- connection to the server. Its arguments (rex.args), which the adapter
-- hands in on standard input, never on the command line:
--
--   op         survey | start | send | stop | view | forget | labels
--              find | look | type, for a terminal the adapter did not make
--   namespace  the namespace of the mux
--   prefix     what the labels of the sessions in question start with
--   label      start: the label of the new session
--   window     start: the label of its window
--   command    start: the program and its arguments
--   env        start: variables for the program, the session token among them
--   text       send: what to hand to the session
--   seen       send: where the input box stood and what its lines held
--              (from_bottom, lines); the text is typed only if they still do
--   name       find, look, type: what the server calls the terminal
--   under      find: process ids, one of which must be in front of it
--   instance   look, type: the instance of the server it was found on
--   program    look, type: the program that was in front of it then (pid,
--              name)
--   screen     look: read its screen too
--
-- A session of maykr's is a session whose label starts with the prefix. Its
-- program runs in the one terminal the adapter made. That terminal's label
-- is the namespace and the id of the server instance that started it; a
-- terminal someone added by hand does not count, and nothing here closes
-- it. The session is
--
--   running  until the terminal says how its program exited,
--   exited   when the program is over and the terminal still there,
--   lost     when the terminal is from an earlier instance of the server:
--            a restarted server restores its sessions with a shell in place
--            of each program, and that shell is not the session,
--   closed   when the terminal is gone and what held it still there: someone
--            closed it, or a stop was cut off. It is no session any more.

local a = rex.args
local SHELL = "com.superlogical.terminal.shell"

local function fail(what, err)
  error(what .. ": " .. tostring(err), 0)
end

-- Whether a call failed because what it named is no longer there.
local function gone(err)
  local text = tostring(err)
  return text:find("code=not_found)", 1, true) ~= nil
    or text:find("code=session_not_found)", 1, true) ~= nil
end

-- The label of a terminal the adapter makes on this instance of the server.
local function terminal_label()
  local status, err = rex.call("server.status")
  if status == nil then fail("server.status", err) end
  return a.namespace .. " " .. status.instance_id
end

-- What the server has under the prefix. `ours`: the terminals the adapter
-- made there, on this instance of the server or on an earlier one.
local function survey(prefix)
  local mine = terminal_label()
  local made_here = a.namespace .. " "
  local list, err = rex.call("session.list")
  if list == nil then fail("session.list", err) end
  local found = {}
  for _, s in ipairs(list.sessions or {}) do
    if s.label:sub(1, #prefix) == prefix then
      local entry = { session_id = s.session_id, label = s.label, state = "closed", ours = {} }
      local here = true
      local _, e1 = rex.call("session.attach", { session_id = s.session_id })
      if e1 ~= nil then
        if not gone(e1) then fail("session.attach", e1) end
        here = false
      end
      local blocks, e2
      if here then
        blocks, e2 = rex.call("session.list_blocks", { session_id = s.session_id })
        if blocks == nil then
          if not gone(e2) then fail("session.list_blocks", e2) end
          here = false
        end
      end
      if here then
        for _, b in ipairs(blocks.blocks or {}) do
          local ours = b.flavor == SHELL and b.label:sub(1, #made_here) == made_here
          if ours then table.insert(entry.ours, b.block_id) end
          if ours and b.label == mine then
            local p, e3 = rex.call("block.method",
              { session_id = s.session_id, block_id = b.block_id, method = "process" })
            -- The program is over when the terminal says how it exited,
            -- and not before: its process may not be there yet, or not be
            -- readable.
            if p == nil then
              if not gone(e3) then fail("process", e3) end
            elseif p.last_exit == nil then
              entry.state = "running"
              entry.block_id = b.block_id
            elseif entry.state ~= "running" then
              entry.state = "exited"
              entry.exit_code = p.last_exit.exit_code
              entry.block_id = b.block_id
            end
          elseif ours and entry.state == "closed" then
            entry.state = "lost"
          end
        end
        table.insert(found, entry)
      end
    end
  end
  return found
end

-- The first of the sessions found that stands so. One id has one session.
-- Should the server hold two all the same, because a start that was cut off
-- went through and was made again, every verb means the first that runs, and
-- a stop ends them all.
local function first(found, state)
  for _, s in ipairs(found) do
    if s.state == state then return s end
  end
end

-- Takes a session away, or what is left of one. Closing its terminal ends
-- the program, also one that ignores the hang-up, and comes back when it is
-- gone. A session of rex that is empty then goes too. In one that is not,
-- someone opened a terminal of their own: the rest is theirs. It loses its
-- label for one that the server chooses, so nothing but the session itself
-- ever lies under the id.
local function clear(s)
  for _, block_id in ipairs(s.ours) do
    local _, e1 = rex.call("block.close", { session_id = s.session_id, block_id = block_id })
    if e1 ~= nil and not gone(e1) then fail("block.close", e1) end
  end
  local left, e2 = rex.call("session.list_blocks", { session_id = s.session_id })
  if left == nil then
    if gone(e2) then return end
    fail("session.list_blocks", e2)
  end
  -- Two requests: the tool has no destroy that it refuses for a session
  -- with a terminal in it.
  local call, args = "session.destroy", { session_id = s.session_id }
  if #(left.blocks or {}) > 0 then
    call, args.label = "session.set_label", ""
  end
  local _, e3 = rex.call(call, args)
  if e3 ~= nil and not gone(e3) then fail(call, e3) end
end

-- A method of the terminal the session's program runs in, or ran in.
local function terminal(s, method, args)
  return rex.call("block.method",
    { session_id = s.session_id, block_id = s.block_id, method = method, args = args })
end

-- How much of the end of a terminal's output is read, in bytes of the
-- output: more than a screen holds, styling included, and far less than a
-- long scrollback. An answer is measured as it is sent, where one byte of
-- styling can take six: ANSWER is the most the server gives at once.
local TAIL = 131072
local ANSWER = 983040

-- The lines the terminal shows, top to bottom, with the terminal's own
-- marks for styling: a dim text can be told from a plain one.
local function screen(s)
  local size, e1 = terminal(s, "size")
  if size == nil then return nil, e1 end
  local all, e2 = terminal(s, "format", { format = "vt", trim = true, max_bytes = TAIL })
  if all == nil then return nil, e2 end
  local text = all.content or ""
  if all.id ~= nil then
    -- More than one answer holds. The screen is the end of it.
    local at = math.max(0, (all.total or 0) - TAIL)
    local cut = at > 0
    text = ""
    repeat
      local part, e3 = terminal(s, "blob_read", { id = all.id, offset = at, max_bytes = ANSWER })
      if part == nil then return nil, e3 end
      local data = part.data or ""
      text = text .. data
      at = at + #data
    until part.eof or #data == 0
    -- The first byte may lie inside a line or inside a sign: the line it
    -- lies in is dropped.
    if cut then text = text:gsub("^[^\n]*\n", "", 1) end
  end
  local lines = {}
  for line in (text .. "\n"):gmatch("([^\n]*)\n") do
    table.insert(lines, (line:gsub("\r$", "")))
  end
  local shown = {}
  for i = math.max(1, #lines - size.rows + 1), #lines do
    table.insert(shown, lines[i])
  end
  return shown
end

-- Whether the lines of `seen` still stand where they stood.
local function unchanged(shown, seen)
  local first = #shown - seen.from_bottom
  if first < 0 then return false end
  for i, line in ipairs(seen.lines or {}) do
    if shown[first + i] ~= line then return false end
  end
  return true
end

-- Hands a text to the program of a terminal and enters it.
local function enter(s, text)
  local _, e1 = rex.call("block.event", {
    session_id = s.session_id,
    block_id = s.block_id,
    event = { type = "paste", payload = { text = text } },
  })
  if e1 ~= nil then fail("paste", e1) end
  local _, e2 = rex.call("block.method", {
    session_id = s.session_id,
    block_id = s.block_id,
    method = "write",
    args = { data = "\r" },
  })
  if e2 ~= nil then fail("the text is typed and not entered", e2) end
end

-- What a running program says and its terminal shows. Each part is asked
-- for by itself: what cannot be told is left out and says why, and the
-- rest still stands.
local function looked_at(s)
  local look = {}
  local status, e1 = terminal(s, "program_status")
  if status ~= nil then look.records = status.records or {} else look.records_error = tostring(e1) end
  local clients, e2 = rex.call("session.list_clients", { session_id = s.session_id })
  if clients ~= nil then
    look.clients = {}
    for _, c in ipairs(clients.clients or {}) do
      table.insert(look.clients, { kind = (c.info or {}).kind, since = c.connected_at })
    end
  else
    look.clients_error = tostring(e2)
  end
  local shown, e3 = screen(s)
  if shown ~= nil then look.lines = shown else look.lines_error = tostring(e3) end
  return look
end

-- A terminal the adapter did not make, by the name the server gives it:
-- the one a person opened. It is found by its full name and by nothing
-- else: a label can be given to any terminal. The answer names the
-- instance of the server; `at` and `process` are left out when there is no
-- such terminal, or its program is over.
local function opened(name)
  local status, err = rex.call("server.status")
  if status == nil then fail("server.status", err) end
  local found = { instance = status.instance_id }
  local resolved, e1 = rex.call("target.resolve", { kinds = { "block" }, queries = { name } })
  if resolved == nil then fail("target.resolve", e1) end
  local result = (resolved.results or {})[1]
  if result == nil or result.status ~= "resolved" then return found end
  local target = result.target or {}
  if target.kind ~= "block" or target.block_id ~= name then return found end
  local at = { session_id = target.session_id, block_id = name }
  local _, e2 = rex.call("session.attach", { session_id = at.session_id })
  if e2 ~= nil then
    if gone(e2) then return found end
    fail("session.attach", e2)
  end
  local blocks, e3 = rex.call("session.list_blocks", { session_id = at.session_id })
  if blocks == nil then
    if gone(e3) then return found end
    fail("session.list_blocks", e3)
  end
  local is_terminal = false
  for _, b in ipairs(blocks.blocks or {}) do
    if b.block_id == name and b.flavor == SHELL then is_terminal = true end
  end
  if not is_terminal then return found end
  local p, e4 = terminal(at, "process")
  if p == nil then
    if gone(e4) then return found end
    fail("process", e4)
  end
  -- A terminal whose program is over reads nothing any more.
  if p.last_exit ~= nil then return found end
  found.at = at
  found.process = p
  return found
end

-- Whether the program in front of a terminal is the one it was found with.
local function in_front(found, program)
  local front = found.process.foreground
  return front ~= nil and front.pid == program.pid and front.name == program.name
end

if a.op == "find" then
  local found = opened(a.name)
  local answer = { instance = found.instance }
  if found.at == nil then return answer end
  local front = found.process.foreground
  if front == nil then return answer end
  for _, pid in ipairs(a.under or {}) do
    if pid == front.pid then
      answer.program = { pid = front.pid, name = front.name }
    end
  end
  return answer
end

if a.op == "look" then
  local found = opened(a.name)
  -- The same name on another instance of the server is another terminal.
  if found.at == nil or found.instance ~= a.instance then return { there = false } end
  local answer = { there = true, in_front = in_front(found, a.program) }
  if answer.in_front and a.screen then answer.look = looked_at(found.at) end
  return answer
end

if a.op == "type" then
  local found = opened(a.name)
  if found.at == nil or found.instance ~= a.instance then return { there = false } end
  -- Another program in front reads what is typed: the shell below, once
  -- the one that was found has left.
  if not in_front(found, a.program) then return { there = true, changed = true } end
  local shown, err = screen(found.at)
  if shown == nil then fail("the screen cannot be read, so nothing is typed", err) end
  if not unchanged(shown, a.seen) then return { there = true, changed = true } end
  enter(found.at, a.text)
  return { there = true, changed = false }
end

if a.op == "survey" then
  return { sessions = survey(a.prefix) }
end

if a.op == "labels" then
  local list, err = rex.call("session.list")
  if list == nil then fail("session.list", err) end
  local found = {}
  for _, s in ipairs(list.sessions or {}) do
    if s.label:sub(1, #a.prefix) == a.prefix then
      table.insert(found, { session_id = s.session_id, label = s.label })
    end
  end
  -- Who is connected, and what sort of program each said it is. A server
  -- that does not say is not asked twice: the sessions are the answer.
  local connected = {}
  local clients = rex.call("client.list")
  for _, c in ipairs((clients or {}).clients or {}) do
    table.insert(connected, { client_id = c.client_id, kind = (c.info or {}).kind })
  end
  return { sessions = found, clients = connected }
end

if a.op == "view" then
  local found = survey(a.prefix)
  local live = first(found, "running")
  if live == nil then
    -- The terminal of a program that ended by itself still shows its last
    -- screen. Nothing else is asked of it, and nothing at all where
    -- another program sits in its place.
    local over = first(found, "exited")
    if over == nil then return { sessions = found } end
    local look = {}
    local last, e0 = screen(over)
    if last ~= nil then look.lines = last else look.lines_error = tostring(e0) end
    return { sessions = found, look = look }
  end
  local look = looked_at(live)
  return { sessions = found, look = look }
end

if a.op == "start" then
  local found = survey(a.prefix)
  if first(found, "running") then return { started = false } end
  -- What is left of an earlier session under the id makes room.
  for _, s in ipairs(found) do clear(s) end
  local made, err = rex.call("session.create", {
    label = a.label,
    initial_windows = { {
      window_label = a.window,
      layout = rex.layout.block{
        flavor = SHELL,
        label = terminal_label(),
        options = {
          -- The program itself, not a shell around it and not `login`,
          -- which would swallow its exit code.
          shell = "none",
          login = false,
          command = a.command,
          env = a.env,
          -- The terminal stays when the program is over: it is the record
          -- of how the program ended.
          exit = { on_completion = false },
        },
      },
    } },
  })
  if made == nil then fail("session.create", err) end
  return { started = true }
end

if a.op == "send" then
  local s = first(survey(a.prefix), "running")
  if s == nil then return { sent = false } end
  if a.seen ~= nil then
    -- The look and the typing are two requests on one connection. In
    -- between, a person can still begin to type: the tool has no write
    -- that it refuses by itself.
    local shown, err = screen(s)
    if shown == nil then fail("the screen cannot be read, so nothing is typed", err) end
    if not unchanged(shown, a.seen) then return { sent = true, changed = true } end
  end
  enter(s, a.text)
  return { sent = true }
end

if a.op == "stop" then
  local stopped = 0
  for _, s in ipairs(survey(a.prefix)) do
    -- Nothing is kept of a session that was stopped. One whose program ended
    -- by itself is the record of how it ended, and stays.
    if s.state == "running" or s.state == "closed" then
      clear(s)
      stopped = stopped + 1
    end
  end
  return { stopped = stopped }
end

if a.op == "forget" then
  local found = survey(a.prefix)
  -- A session that runs is not one to forget, and what an earlier one left
  -- under its id goes with the next start.
  if first(found, "running") then return { forgotten = 0 } end
  for _, s in ipairs(found) do clear(s) end
  return { forgotten = #found }
end

fail("op", "no such verb: " .. tostring(a.op))
