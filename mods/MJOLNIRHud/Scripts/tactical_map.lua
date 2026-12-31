-- PWR map presentation only. Native code collects and filters the simulation
-- snapshot. No actor scans, movement writes, polling while closed, or UI focus.
local L = rawget(_G, "MJOLNIRLocale") or dofile("mods/MJOLNIRCore/Scripts/Locale.lua").english()
local Map = {}
local ROOT = "/Game/MJOLNIR/TacticalMap/"
local CLASS = "/Game/MJOLNIR/UI/WBP_MJOLNIRTacticalMap.WBP_MJOLNIRTacticalMap_C"
local KINDS = { self=true, player=true, hog=true, tank=true, banshee=true, pelican=true, base=true, capture=true }
local LIMITS = {
    ready={0,1}, status={-32,32}, tick={0,2147483647}, sampled_ms={0,9007199254740991},
    layout={0,32767}, team={-1,7}, local_index={-1,15}, local_user={-1,3}, phase={0,3},
}
local CYAN = {R=.35,G=.86,B=.93,A=1}
local WHITE = {R=.9,G=.95,B=.96,A=1}
local YELLOW = {R=1,G=.85,B=.35,A=1}
local RED = {R=1,G=.36,B=.3,A=1}
local BLUE = {R=.3,G=.65,B=1,A=1}
local MUTED = {R=.55,G=.66,B=.69,A=1}

local function number(word, low, high, whole)
    if type(word) ~= "string" or (whole and not word:match("^%-?%d+$")) then return nil end
    local n = tonumber(word)
    if not n or n ~= n or n < low or n > high then return nil end
    return n
end

function Map.parse(raw)
    if type(raw) ~= "string" or #raw > 16384 or raw:sub(-1) ~= "\n" then return nil end
    raw = raw:gsub("\r\n", "\n")
    if raw:sub(1, 14) ~= "warfare-map 1\n" then return nil end
    local s, ids, ended = {markers={}}, {}, false
    for line in raw:sub(15):gmatch("([^\n]+)\n") do
        if ended then return nil end
        local w = {}
        for word in line:gmatch("%S+") do w[#w+1] = word end
        local key = table.remove(w, 1)
        if key ~= "marker" and s[key] ~= nil then return nil end
        if LIMITS[key] then
            if #w ~= 1 then return nil end
            s[key] = number(w[1], LIMITS[key][1], LIMITS[key][2], true)
            if s[key] == nil then return nil end
        elseif key == "instance" then
            if #w ~= 1 or not w[1]:match("^%d+$") or #w[1] > 20 then return nil end
            s.instance = w[1]
        elseif key == "bounds" then
            if #w ~= 4 then return nil end
            s.bounds = {}
            for i, expected in ipairs({-1000,-1000,1000,1000}) do
                s.bounds[i] = number(w[i], expected, expected, false)
                if not s.bounds[i] then return nil end
            end
        elseif key == "score" then
            if #w ~= 2 then return nil end
            s.score = {number(w[1],0,32767,true), number(w[2],0,32767,true)}
            if s.score[1] == nil or s.score[2] == nil then return nil end
        elseif key == "marker" then
            if #w ~= 6 or not KINDS[w[1]] or #s.markers >= 64 then return nil end
            local m = {kind=w[1], id=number(w[2],0,4294967295,true), team=number(w[3],-1,7,true),
                x=number(w[4],-100000,100000), y=number(w[5],-100000,100000), heading=number(w[6],-360,360)}
            if not (m.id and m.team and m.x and m.y and m.heading) then return nil end
            if (m.kind == "base" and m.id > 1) or (m.kind == "capture" and m.id > 2) then return nil end
            local id = m.kind .. ":" .. w[2]
            if ids[id] then return nil end
            ids[id] = true
            s.markers[#s.markers+1] = m
        elseif key == "end" then
            if #w ~= 1 or number(w[1],0,64,true) ~= #s.markers then return nil end
            ended = true
        else return nil end
    end
    if not ended or not (s.instance and s.bounds and s.score) then return nil end
    for key in pairs(LIMITS) do if s[key] == nil then return nil end end
    if s.ready == 1 and (s.status ~= 2 or s.instance == "0" or s.sampled_ms == 0
        or s.layout ~= 3 or s.team < 0 or s.team > 1 or s.local_index < 0 or s.local_user < 0) then return nil end
    -- Defence in depth: enemy players/occupied vehicles never reach the UI.
    local selves = 0
    for _, m in ipairs(s.markers) do
        if m.kind ~= "base" and m.kind ~= "capture" and m.team ~= -1 and m.team ~= s.team then return nil end
        if (m.kind == "self" or m.kind == "player" or m.kind == "pelican") and m.team ~= s.team then return nil end
        if m.kind == "self" then
            selves = selves + 1
            if selves > 1 or m.id % 65536 ~= s.local_index then return nil end
        end
    end
    return s
end

function Map.project(x, y, view)
    -- Exact authored metres. UE's Y-axis reflection is already removed by the
    -- native simulation; north is +Y and must map toward the top of the image.
    if x < -1000 or x > 1000 or y < -1000 or y > 1000 then return nil end
    local zoom, cx, cy = view and view.zoom or 1, view and view.x or 0, view and view.y or 0
    local half = 1000 / zoom
    if math.abs(x-cx)>half or math.abs(y-cy)>half then return nil end
    return 1030 + (x-cx)*.55*zoom, 760 - (y-cy)*.55*zoom
end

local function valid(w) return w and w:IsValid() end
local function text(w, value) w:SetText(FText(value)) end

local function teammateLabel(match, id, displayName)
    local p=match.players[id % 65536]
    local label=p and (p.display or p.name) or L("warfare.map.teammate", "TEAMMATE")
    label=displayName(tostring(label)):gsub("[%z\1-\31\127]","")
    if #label<=20 then return label end
    local count=0
    for at in label:gmatch("()[^\128-\191]") do
        count=count+1
        if count>20 then return label:sub(1,at-1) end
    end
    return label
end

local function teammateNames(s, match, displayName)
    -- Only the native snapshot's already team-filtered player IDs may supply
    -- labels. Do not enumerate the roster or reveal otherwise hidden names.
    local names={}
    if s then
        for _,m in ipairs(s.markers) do
            if m.kind=="player" then
                local label=teammateLabel(match,m.id,displayName)
                names[#names+1]=tostring(m.id)..":"..#label..":"..label
                if #names==16 then break end
            end
        end
    end
    return table.concat(names,"|")
end

local function sameContent(a,b)
    if not a or not b then return a==b end
    if a.team~=b.team or a.phase~=b.phase or a.score[1]~=b.score[1] or a.score[2]~=b.score[2]
        or #a.markers~=#b.markers then return false end
    for i,m in ipairs(a.markers) do
        local n=b.markers[i]
        if m.kind~=n.kind or m.id~=n.id or m.team~=n.team or m.x~=n.x or m.y~=n.y or m.heading~=n.heading then return false end
    end
    return true
end

function Map.new(deps)
    local self = {open=false, next=0, textures={}, items={}, zoom=1}
    local pending, snapshot, refreshed, lastKey, lastZoom

    function self.close(release)
        if valid(self.widget) then self.widget:SetVisibility(1) end
        self.open, pending, snapshot, refreshed, self.drawn, self.visible = false, nil, nil, nil, false, false
        if release then self.widget, self.items, self.match, self.zoom = nil, {}, nil, 1 end
    end

    function self.cycleZoom()
        if not self.open or deps.blocked() or deps.hidden() then return end
        local t=deps.now()
        if lastZoom and t-lastZoom<.25 then return end
        lastZoom=t
        self.zoom=self.zoom==1 and 2 or self.zoom==2 and 4 or 1
        self.next=0
    end

    function self.accept(s, now, instance, localIndex)
        if not s or s.ready ~= 1 or s.phase == 3 or s.instance ~= instance or s.local_index ~= localIndex then
            snapshot, pending, refreshed = nil, nil, nil
            return false
        end
        local previous = snapshot or pending
        if not previous or previous.instance ~= s.instance or previous.team ~= s.team
            or previous.local_index ~= s.local_index then
            snapshot, pending, refreshed = nil, s, now
            return false
        end
        if s.tick > previous.tick and s.sampled_ms > previous.sampled_ms then
            if not snapshot and now - refreshed > 2 then pending, refreshed = s, now; return false end
            snapshot, pending, refreshed = s, nil, now
            return true
        end
        if refreshed and now - refreshed > 2 then snapshot, pending, refreshed = nil, s, now end
        return false
    end

    function self.toggle()
        if deps.blocked() then return end
        local match = deps.match()
        if not match or match.code ~= "PWR" or match.variant ~= "warfare" or match.over or deps.hidden() then return end
        local t = deps.now()
        if lastKey and t - lastKey < .25 then return end
        lastKey = t
        if self.open then self.close(); return end
        if self.match ~= match then self.close(true); self.match = match end
        self.open, self.next = true, 0
    end

    local captions = {}
    local function caption(w, key, value)
        if captions[key] == value then return end
        local block = w[key]
        if not valid(block) then return end
        text(block, value)
        if value ~= "" and deps.fit then deps.fit.slot(block) end
        captions[key] = value
    end

    function self.refreshLanguage()
        local w = self.widget
        if not valid(w) then return end
        captions = {}
        L.bind(w, "tactical")
        if w.North then caption(w, "North", L("warfare.compass.n", "N")) end
        if deps.fit then
            for _, name in ipairs({ "Eyebrow", "Title", "Mode", "ScoreTitle", "ObjectivesTitle",
                    "LegendTitle", "LegendText0", "LegendText5", "IntelNote" }) do
                deps.fit.slot(w[name])
            end
        end
        self.drawn = false -- repaint on the next scheduled telemetry update
    end

    local function ensure()
        if valid(self.widget) then return self.widget end
        self.widget = deps.createWidget(CLASS, 44)
        if not valid(self.widget) then return nil end
        local w = self.widget
        -- Fit the captions after choosing the face. No type work in
        -- the live marker loop or when the map pans.
        if deps.fit and deps.fit.type then
            for _, name in ipairs({ "Eyebrow", "Title", "Mode", "ScoreTitle", "ObjectivesTitle", "LegendTitle" }) do
                pcall(deps.fit.type.apply, w[name], name == "Title" and "title" or "heading", 130)
            end
            for _, name in ipairs({ "RedScore", "BlueScore", "Position", "TeamStatus", "North",
                    "Scale", "LiveStatus", "Site0", "Site1", "Site2" }) do
                pcall(deps.fit.type.apply, w[name], "location", 67)
            end
        end
        self.refreshLanguage()
        for i=0,63 do self.items[i+1] = {icon=w["Mark"..i],label=w["Label"..i]} end
        local ksl = StaticFindObject("/Script/Engine.Default__KismetSystemLibrary")
        for kind in pairs(KINDS) do
            local name = kind == "self" and "player" or kind
            if not self.textures[name] or not self.textures[name]:IsValid() then
                self.textures[name] = ksl:LoadAsset_Blocking(ksl:Conv_SoftObjPathToSoftObjRef(
                    ksl:MakeSoftObjectPath(ROOT .. "T_PWR_" .. name .. ".T_PWR_" .. name)))
            end
        end
        return w
    end

    local function draw(w, s, match)
        for _, item in ipairs(self.items) do item.icon:SetVisibility(1); item.label:SetVisibility(1) end
        -- Resolve every caption once. Resetting a site to WAITING on every
        -- move would trigger a pair of redundant text and layout updates.
        local labels = {
            RedScore = L("warfare.map.red_score", "RED   {score}", { score = s and string.format("%03d", s.score[1]) or "--" }),
            BlueScore = L("warfare.map.blue_score", "BLUE  {score}", { score = s and string.format("%03d", s.score[2]) or "--" }),
            Position = "", TeamStatus = "",
        }
        for i=0,2 do
            labels["Site"..i] = L("warfare.map.wait", "{site}   /   WAITING", { site = string.char(65+i) })
        end
        local view={zoom=self.zoom,x=0,y=0}
        if s and self.zoom>1 then
            for _,m in ipairs(s.markers) do if m.kind=="self" then
                local limit=1000-1000/self.zoom
                view.x=math.max(-limit,math.min(limit,m.x)); view.y=math.max(-limit,math.min(limit,m.y))
                break
            end end
        end
        local imageSize=1100*self.zoom
        w.Overview.Slot:SetSize({X=imageSize,Y=imageSize})
        w.Overview.Slot:SetPosition({X=550-(view.x+1000)/2000*imageSize,Y=550-(1000-view.y)/2000*imageSize})
        for i=1,4 do w["GridX"..i]:SetVisibility(self.zoom==1 and 3 or 1);w["GridY"..i]:SetVisibility(self.zoom==1 and 3 or 1) end
        for i=0,4 do w["GridCol"..i]:SetVisibility(self.zoom==1 and 3 or 1);w["GridRow"..i]:SetVisibility(self.zoom==1 and 3 or 1) end
        labels.Scale = self.zoom == 1 and L("warfare.map.north", "NORTH UP  /  2 KM x 2 KM")
            or L("warfare.map.follow", "FOLLOW {zoom}x  /  {width} M ACROSS",
                { zoom = self.zoom, width = math.floor(2000 / self.zoom) })
        if not s then
            labels.LiveStatus = L("warfare.map.acquiring", "ACQUIRING FIELD TELEMETRY")
            return labels
        end
        labels.LiveStatus = s.phase == 0 and L("warfare.map.warmup", "WARMUP")
            or s.phase == 1 and L("warfare.map.insertion", "PELICAN INSERTION")
            or L("warfare.map.live", "LIVE FIELD TELEMETRY")
        labels.TeamStatus = s.team == 0 and L("warfare.map.red_team", "RED TEAM") or L("warfare.map.blue_team", "BLUE TEAM")
        for i,m in ipairs(s.markers) do
            local x,y = Map.project(m.x,m.y,view)
            if m.kind == "capture" and m.id <= 2 then
                local owner = m.team == 0 and L("warfare.red", "RED") or m.team == 1 and L("warfare.blue", "BLUE")
                    or L("warfare.neutral", "NEUTRAL")
                labels["Site"..m.id] = string.char(65+m.id) .. "   /   " .. owner
                w["Site"..m.id]:SetColorAndOpacity({SpecifiedColor=m.team==0 and RED or m.team==1 and BLUE or MUTED,ColorUseRule=0})
            end
            if m.kind == "self" then
                local column = string.char(65 + math.max(0, math.min(4, math.floor((m.x + 1000) / 400))))
                local row = 1 + math.max(0, math.min(4, math.floor((1000 - m.y) / 400)))
                labels.Position = L("warfare.map.position", "GRID {cell}  /  {x}, {y} M",
                    { cell = column .. row, x = string.format("%.0f", m.x), y = string.format("%.0f", m.y) })
            end
            if x then
                local item = self.items[i]
                local iconKind = m.kind == "self" and "player" or m.kind
                local size = (m.kind == "capture" or m.kind == "base") and 42 or m.kind == "self" and 36 or 30
                local color = m.kind == "self" and YELLOW or (m.kind=="base" or m.kind=="capture")
                    and (m.team==0 and RED or m.team==1 and BLUE or MUTED) or m.team==-1 and WHITE or CYAN
                if item.kind ~= iconKind then item.icon:SetBrushFromTexture(self.textures[iconKind],false); item.kind=iconKind end
                item.icon.Slot:SetPosition({X=x-480-size/2,Y=y-210-size/2})
                item.icon.Slot:SetSize({X=size,Y=size})
                item.icon.Slot:SetZOrder(m.kind=="self" and 1000 or m.kind=="player" and 500 or 200)
                item.label.Slot:SetZOrder(m.kind=="self" and 1001 or 501)
                item.icon:SetColorAndOpacity(color)
                item.icon:SetRenderTransformAngle((m.kind=="base" or m.kind=="capture") and 0 or (90-m.heading))
                item.icon:SetVisibility(3)
                local label = ""
                if m.kind == "self" then label = L("warfare.map.you", "YOU")
                elseif m.kind == "base" then
                    label = m.team == 0 and L("warfare.map.red_base", "RED BASE") or L("warfare.map.blue_base", "BLUE BASE")
                elseif m.kind == "capture" then label=string.char(65+m.id)
                elseif m.kind == "player" then
                    label=teammateLabel(match,m.id,deps.displayName)
                end
                if label ~= "" then
                    -- The 240 x 32.4 label stays inside the clipped map,
                    -- even when the icon is exactly on a projected edge.
                    labels["Label"..(i-1)] = label
                    local top = math.max(0, math.min(1067, (m.kind=="base" and y-42 or y-13)-210))
                    item.label.Slot:SetPosition({X=math.min(x+size/2+5,1340)-480,Y=top})
                    item.label:SetColorAndOpacity({SpecifiedColor=color,ColorUseRule=0})
                    item.label:SetVisibility(3)
                end
            end
        end
        return labels
    end

    function self.tick()
        if not self.open then return end
        local match, t = deps.match(), deps.now()
        if not match or match ~= self.match or match.code ~= "PWR" or match.variant ~= "warfare" then
            self.close(true); return
        end
        -- A chat/pause/HUD gate is temporary. Keep the collapsed pool for the
        -- same world instead of attaching another widget on every reopening.
        if match.over or deps.hidden() or deps.blocked() then self.close(false); return end
        if t < self.next then return end
        self.next = t + .2
        local w = ensure()
        if not w then return end
        local pad = deps.gamepad and deps.gamepad() or false
        if not self.drawn or self.pad ~= pad then
            self.pad = pad
            if w.CloseHint then
                caption(w, "CloseHint", pad and L("warfare.map.close_pad", "VIEW + UP   CLOSE     VIEW + DOWN   ZOOM")
                    or L("warfare.map.close_key", "[ M ]  CLOSE MAP     [ N ]  ZOOM"))
            end
        end
        local s
        if deps.pump then deps.pump(); s=Map.parse(deps.read()) end
        local accepted = match.warfare and match.warfare.snapshot
        self.accept(s,t,accepted and accepted.instance,deps.localIndex())
        -- Native timestamps advance even when nothing visible moved. Avoid
        -- re-invalidating the entire Slate tree for an identical map frame.
        -- HUD identity can resolve independently of native pose telemetry.
        local names=teammateNames(snapshot,match,deps.displayName)
        if not self.drawn or self.lastZoom~=self.zoom or names~=self.lastNames or not sameContent(snapshot,self.lastDraw) then
            for key, value in pairs(draw(w, snapshot, match)) do caption(w, key, value) end
            self.drawn,self.lastDraw,self.lastZoom,self.lastNames=true,snapshot,self.zoom,names
        end
        if not self.visible then w:SetVisibility(3);self.visible=true end
    end

    function self.bind()
        if not RegisterKeyBind then return end
        -- UE4SS calls a bind on its own thread; the map is a widget.
        local function key(code,name,fn)
            local function run()
                local ok,err=pcall(fn); if not ok then deps.log("tactical map "..name..": "..tostring(err)) end
            end
            RegisterKeyBind(code,{},function() ExecuteInGameThread(run) end)
        end
        key(0x4D,"key",self.toggle)
        key(0x4E,"zoom",self.cycleZoom)
    end
    return self
end
return Map
