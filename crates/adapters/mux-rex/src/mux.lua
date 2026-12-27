-- One verb of the Mux facade is one run of this script: one process and one
-- connection to the server. Its arguments (rex.args), which the adapter
-- hands in on standard input, never on the command line:
--
--   op         survey | start | send | stop | view | forget | reach | beside
--              apps | show, to bring a session before a person
--              find | look | type, for a terminal the adapter did not make
--   namespace  the namespace of the mux
--   id         the summon the verb is about; without it, a survey is of
--              every terminal in the namespace
--   tail       start: the label of the new terminal, after its head
--   project    start: the label of the session of rex the terminal goes into
--              beside: the label of the sessions of rex that are looked into
--   window     start: the label of its window, which is its tab in the app
--   give_up    start, forget: a terminal that a restart of the server left, and
--              in which a program runs by now, is not closed: it gets this
--              label, and is a person's from then on
--   command    start: the program and its arguments
--   env        start: variables for the program, the session token among them
--   text       send: what to hand to the session
--   seen       send: where the input box stood and what its lines held
--              (from_bottom, lines); the text is typed only if they still do
--   session_id, window_id
--              show: the window to go to, as `apps` gave it
--   clients    show: whom to ask, by what the server calls each
--   each_ms    show: how long each of them is waited for
--   name       find, look, type: what the server calls the terminal
--   under      find: process ids, one of which must be in front of it
--   instance   look, type: the instance of the server it was found on
--   program    look, type: the program that was in front of it then (pid,
--              name)
--   screen     look: read its screen too
--
-- A session of maykr's is one terminal, and its label says whose it is:
--
--   <namespace>@<mark>/<tail>
--
-- The mark is of the instance of the server that started it, the tail names
-- the summon and what it was started with. The terminal sits in a window of
-- its own, which is its tab in the app, in the session of rex that carries
-- the name of its Project. Neither name is read back: a terminal is found by
-- its label in whatever session and window it is, so a person may move its
-- tab, rename it, or split a terminal of their own off beside it. Such a
-- terminal does not count, and nothing here closes it. The session is
--
--   running  until the terminal says how its program exited,
--   exited   when the program is over and the terminal still there,
--   lost     when the terminal is from an earlier instance of the server:
--            a restarted server restores its terminals with a shell in place
--            of each program, and that shell is not the session.
--
-- No terminal under the id: there is no session. Someone closed it, or it
-- was stopped.
--
-- Nothing here ever takes a session of rex away, or a window: every session
-- of a Project lives in one, beside what a person keeps there. A terminal
-- the adapter made is closed by what the server calls it, and by nothing
-- else.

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

-- The mark of an instance of the server: eight hex digits of a sum over its
-- whole id. `label.rs` has the same sum with the same three numbers. It
-- stays below 2^52 at every step, where the numbers of Lua are still exact.
local function mark_of(instance)
  local sum = 2166136261
  for i = 1, #instance do
    sum = (sum * 1000003 + instance:byte(i)) % 4294967296
  end
  return string.format("%04x%04x", math.floor(sum / 65536), sum % 65536)
end

-- How a mark is spelled, and the id of an instance of the server: in small
-- letters, as this script and the server write them. Another spelling is
-- another hand's.
local HEX = "[0-9a-f]"
local MARK = "^" .. HEX:rep(8) .. "$"
local INSTANCE = "^" .. HEX:rep(8) .. "%-" .. HEX:rep(4) .. "%-" .. HEX:rep(4) .. "%-"
  .. HEX:rep(4) .. "%-" .. HEX:rep(12) .. "$"

-- One look at the server: its sessions, and the terminals the adapter made
-- there. With an id, the ones under that id; without, all in the namespace.
--
--   mark      of this instance of the server
--   sessions  every session of rex, as the server lists them
--   holds     by session id: a terminal of this namespace sits in it
--   found     the terminals, each with its label, its tail, where it is,
--             and how it stands
--   strays    without an id: terminals whose labels begin like one of the
--             namespace and are none, each with where it is
--   beside    of the verb beside: the terminals of others in the sessions of
--             rex with that label, each with where it is and the process it
--             started, where the server can tell. One whose program is over is
--             left out: nothing runs there
--
-- Every session is looked into, not only the Project's: a person may move a
-- tab. A session or a terminal that goes while this looks is passed over.
-- Anything else that fails, fails the look: what is not known stops.
local function look(id)
  local head = a.namespace .. "@"
  -- A terminal of an earlier maykr carried the namespace, a blank and the
  -- id of its instance, and nothing else. Nothing here reads that form. One
  -- that is still open is a session nobody would see, beside which a second
  -- one would be started. A label that only begins so is a person's: the
  -- namespace is a word, and a blank may follow a word.
  local old = a.namespace .. " "
  local under = id and (id .. " ") or ""
  local status, e0 = rex.call("server.status")
  if status == nil then fail("server.status", e0) end
  local all, e1 = rex.call("session.attach_all", { event_scope = "session" })
  if all == nil then fail("session.attach_all", e1) end
  local seen = {
    mark = mark_of(status.instance_id),
    sessions = all.sessions or {},
    holds = {},
    found = {},
    strays = {},
    beside = {},
  }
  for _, s in ipairs(seen.sessions) do
    local blocks, e2 = rex.call("session.list_blocks", { session_id = s.session_id })
    if blocks == nil and not gone(e2) then fail("session.list_blocks", e2) end
    for _, b in ipairs((blocks or {}).blocks or {}) do
      local label = b.label or ""
      if b.flavor == SHELL and label:sub(1, #old) == old and label:sub(#old + 1):match(INSTANCE) then
        -- By its label and its session for a person who reads, and by what
        -- the server calls the two: labels are not unique.
        error("a session of an earlier maykr is still open, close it: the terminal labelled \""
          .. label .. "\" (" .. tostring(b.block_id) .. ") in the session \"" .. tostring(s.label)
          .. "\" (" .. tostring(s.session_id) .. ")", 0)
      end
      if a.op == "beside" and b.flavor == SHELL and s.label == a.project and label:sub(1, #head) ~= head then
        local p, e4 = rex.call("block.method",
          { session_id = s.session_id, block_id = b.block_id, method = "process" })
        if p == nil and not gone(e4) then fail("process", e4) end
        if p ~= nil and p.last_exit == nil then
          table.insert(seen.beside, {
            label = label,
            block_id = b.block_id,
            session = s.label,
            session_id = s.session_id,
            pid = (p.child or {}).pid,
          })
        end
      end
      if b.flavor == SHELL and label:sub(1, #head) == head then
        seen.holds[s.session_id] = true
        local mark = label:sub(#head + 1, #head + 8)
        local tail = nil
        if mark:match(MARK) and label:sub(#head + 9, #head + 9) == "/" then
          tail = label:sub(#head + 10)
        end
        if tail == nil then
          if id == nil then
            table.insert(seen.strays, {
              label = label,
              block_id = b.block_id,
              session = s.label,
              session_id = s.session_id,
            })
          end
        elseif tail:sub(1, #under) == under then
          local t = {
            label = label,
            tail = tail,
            session = s.label,
            session_id = s.session_id,
            block_id = b.block_id,
            window_id = b.window_id,
          }
          if mark ~= seen.mark then
            t.state = "lost"
            table.insert(seen.found, t)
          else
            local p, e3 = rex.call("block.method",
              { session_id = s.session_id, block_id = b.block_id, method = "process" })
            -- The program is over when the terminal says how it exited,
            -- and not before: its process may not be there yet, or not be
            -- readable.
            if p == nil then
              if not gone(e3) then fail("process", e3) end
            else
              if p.last_exit == nil then
                t.state = "running"
              else
                t.state = "exited"
                t.exit_code = p.last_exit.exit_code
              end
              table.insert(seen.found, t)
            end
          end
        end
      end
    end
  end
  return seen
end

-- The look of a verb about one session, which names it. Without an id a
-- look is of every terminal in the namespace: a stop would end the agents
-- of every Project on the server, a forgetting would take every record
-- away, and a text would go to whichever terminal comes first.
local function look_at_one()
  if type(a.id) ~= "string" or a.id == "" then
    fail(tostring(a.op), "it names no session")
  end
  return look(a.id)
end

-- The first of the terminals found that stands so. One id has one session.
-- Should the server hold two all the same, because a start that was cut off
-- went through and was made again, every verb means the first that runs, and
-- a stop ends them all.
local function first(found, state)
  for _, t in ipairs(found) do
    if t.state == state then return t end
  end
end

-- Closes a terminal the adapter made, by what the server calls it. Closing
-- ends the program, also one that ignores the hang-up, and comes back when it
-- is gone. Its window goes with it when nothing else is in it; a terminal a
-- person split off beside it keeps the window. One that is gone already is
-- closed. Says whether this close ended it: false when the server knew no
-- such terminal in that session, which it says of one that is closed and of
-- one whose tab was moved to another session since the look.
local function close(t)
  local _, err = rex.call("block.close", { session_id = t.session_id, block_id = t.block_id })
  if err ~= nil and not gone(err) then fail("block.close", err) end
  return err == nil
end

-- A method of the terminal the session's program runs in, or ran in.
local function terminal(s, method, args)
  return rex.call("block.method",
    { session_id = s.session_id, block_id = s.block_id, method = method, args = args })
end

-- Whether a terminal is a person's by now, which an earlier session left
-- under the id. A restart of the server left a shell there, and a person may
-- have started something in it. Then this takes maykr's label away, where
-- the adapter asks for that. A shell at its prompt is the process in front:
-- the one the terminal started, or a login shell, which is named with a
-- dash. Where nobody can tell what is in front, it counts as in use.
local function given_up(t)
  if t.state ~= "lost" or a.give_up == nil then return false end
  local p, e1 = terminal(t, "process")
  if p == nil then
    if gone(e1) then return false end
    fail("process", e1)
  end
  local front = p.foreground
  local at_prompt = front ~= nil
    and (front.pid == (p.child or {}).pid or (front.argv0 or ""):sub(1, 1) == "-")
  if p.last_exit ~= nil or at_prompt then return false end
  local _, e2 = rex.call("session.set_block_label",
    { session_id = t.session_id, block_id = t.block_id, label = a.give_up })
  if e2 ~= nil and not gone(e2) then fail("session.set_block_label", e2) end
  return true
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
  local said = {}
  local status, e1 = terminal(s, "program_status")
  if status ~= nil then said.records = status.records or {} else said.records_error = tostring(e1) end
  local clients, e2 = rex.call("session.list_clients", { session_id = s.session_id })
  if clients ~= nil then
    said.clients = {}
    for _, c in ipairs(clients.clients or {}) do
      table.insert(said.clients, { kind = (c.info or {}).kind })
    end
  else
    said.clients_error = tostring(e2)
  end
  local shown, e3 = screen(s)
  if shown ~= nil then said.lines = shown else said.lines_error = tostring(e3) end
  return said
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
  local seen = look(a.id)
  return { sessions = seen.found, strays = seen.strays }
end

if a.op == "beside" then
  if type(a.project) ~= "string" then fail("beside", "it names no project") end
  return { beside = look().beside }
end

if a.op == "reach" then
  -- Nothing but an answer: a server that is away says so.
  local status, err = rex.call("server.status")
  if status == nil then fail("server.status", err) end
  return { instance = status.instance_id }
end

if a.op == "apps" then
  -- Where the terminal of a session is, and who is connected to the server.
  -- Without an id only the second: nothing is looked for then.
  local answer = {}
  if a.id ~= nil then
    local found = look(a.id).found
    -- The one that runs. Else the one whose program ended by itself, which
    -- still shows its last screen. Else what a restart of the server left in
    -- its place.
    local t = first(found, "running") or first(found, "exited") or found[1]
    if t ~= nil then
      answer.terminal = { session_id = t.session_id, window_id = t.window_id }
    end
  end
  -- Every client, with what it says it is, the label a person gave it, and
  -- whether its connection stands. Which of them is an app to ask is worked
  -- out by the adapter, where it can be tested without a server.
  local listed, err = rex.call("client.list")
  if listed == nil then fail("client.list", err) end
  answer.clients = {}
  for _, c in ipairs(listed.clients or {}) do
    local info = c.info or {}
    table.insert(answer.clients, {
      id = c.client_id,
      kind = info.kind,
      label = info.label,
      name = info.name,
      state = c.connection_state,
    })
  end
  return answer
end

if a.op == "show" then
  -- Asks each client to go to the window, one after the other, whatever the
  -- one before did. Each is waited for as long as the adapter says, which
  -- shares its time out among them. One that gives no answer in its share is
  -- not told that nobody waits any more, and may still go later: that is no
  -- yes.
  local asked = {}
  for _, client in ipairs(a.clients or {}) do
    local _, err = rex.call("client.perform", {
      client_id = client,
      action = "session.select",
      args = { session_id = a.session_id, window_id = a.window_id },
      timeout_ms = a.each_ms,
    })
    local outcome = { client = client, went = false }
    -- A request that is not performed fails, and says why: the client is not
    -- there, cannot be asked, declines, or gives no answer in its time. One
    -- that did not fail was answered by the client, with what its action
    -- returned, which may be nothing at all. That is all the server tells:
    -- the app said that it performed the action. No request reads back what
    -- an app shows.
    if err == nil then
      outcome.went = true
    else
      outcome.error = tostring(err)
    end
    table.insert(asked, outcome)
  end
  return { asked = asked }
end

if a.op == "view" then
  local found = look_at_one().found
  local live = first(found, "running")
  if live == nil then
    -- The terminal of a program that ended by itself still shows its last
    -- screen. Nothing else is asked of it, and nothing at all where
    -- another program sits in its place.
    local over = first(found, "exited")
    if over == nil then return { sessions = found } end
    local last, e0 = screen(over)
    local shown = {}
    if last ~= nil then shown.lines = last else shown.lines_error = tostring(e0) end
    return { sessions = found, look = shown }
  end
  return { sessions = found, look = looked_at(live) }
end

if a.op == "start" then
  local seen = look_at_one()
  if first(seen.found, "running") then return { started = false } end
  -- The session of the Project is the one whose label is its name, sign for
  -- sign: one that only resembles it is another's. A person may have made
  -- it, and it is used as it is. Of several with the name, the one that
  -- holds a terminal of this namespace already, else the first the server
  -- lists.
  local home = nil
  for _, s in ipairs(seen.sessions) do
    if s.label == a.project and (home == nil or (seen.holds[s.session_id] and not seen.holds[home.session_id])) then
      home = s
    end
  end
  local terminal = rex.layout.block{
    flavor = SHELL,
    label = a.namespace .. "@" .. seen.mark .. "/" .. a.tail,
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
  }
  if home == nil then
    local made, err = rex.call("session.create", {
      label = a.project,
      initial_windows = { { window_label = a.window, layout = terminal } },
    })
    if made == nil then fail("session.create", err) end
  else
    -- Window and terminal in one request, and the window a person looks at
    -- stays the one in front: a start never takes anybody anywhere.
    local made, err = rex.call("session.new_window", {
      session_id = home.session_id,
      window_label = a.window,
      focus = false,
      layout = terminal,
    })
    if made == nil then fail("session.new_window", err) end
  end
  -- Only now what an earlier session left under the id makes room: a start
  -- that failed has left the record of how the one before ended.
  for _, t in ipairs(seen.found) do
    if not given_up(t) then close(t) end
  end
  return { started = true }
end

if a.op == "send" then
  -- Only into a terminal whose program has not ended: one that has takes
  -- what is written to it without a word, and drops it.
  local t = first(look_at_one().found, "running")
  if t == nil then return { sent = false } end
  if a.seen ~= nil then
    -- The look and the typing are two requests on one connection. In
    -- between, a person can still begin to type: the tool has no write
    -- that it refuses by itself.
    local shown, err = screen(t)
    if shown == nil then fail("the screen cannot be read, so nothing is typed", err) end
    if not unchanged(shown, a.seen) then return { sent = true, changed = true } end
  end
  enter(t, a.text)
  return { sent = true }
end

if a.op == "stop" then
  local stopped = 0
  -- A terminal that is not where the look found it may run on elsewhere: a
  -- person can move its tab between the look and the close. So a close that
  -- found nothing is followed by another look, and a stop that comes back
  -- has left nothing running under the id. Three looks: nobody moves a tab
  -- that often in the time of one run.
  for _ = 1, 3 do
    local missed = false
    for _, t in ipairs(look_at_one().found) do
      -- Nothing is kept of a session that was stopped. One whose program
      -- ended by itself is the record of how it ended, and stays.
      if t.state == "running" then
        if close(t) then stopped = stopped + 1 else missed = true end
      end
    end
    if not missed then return { stopped = stopped } end
  end
  fail("stop", "the terminal moved away before every close")
end

if a.op == "forget" then
  local found = look_at_one().found
  -- A session that runs is not one to forget, and what an earlier one left
  -- under its id goes with the next start.
  if first(found, "running") then return { forgotten = 0 } end
  for _, t in ipairs(found) do
    if not given_up(t) then close(t) end
  end
  return { forgotten = #found }
end

fail("op", "no such verb: " .. tostring(a.op))
