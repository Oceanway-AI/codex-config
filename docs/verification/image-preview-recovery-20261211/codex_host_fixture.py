#!/usr/bin/env python3
"""Real Codex host + real Config stdio, deterministic loopback model/image fixtures.
No external model, credentials or generation. Pass --codex and --mcp binaries.
"""
import argparse, base64, json, os, pathlib, shutil, struct, subprocess, tempfile, threading, time, zlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

args = argparse.ArgumentParser()
args.add_argument('--codex', required=True)
args.add_argument('--mcp', required=True)
args.add_argument('--keep', action='store_true')
args = args.parse_args()
root = pathlib.Path(tempfile.mkdtemp(prefix='Config 图片 Codex fixture ')).resolve()
home = root / 'config'; home.mkdir()
codex_home = root / 'codex'; codex_home.mkdir()
state = {'posts': 0, 'model_calls': 0, 'image_inputs': 0, 'turn_calls': 0, 'tool_names': []}

def chunk(kind, data):
    return struct.pack('>I', len(data)) + kind + data + struct.pack('>I', zlib.crc32(kind+data))
png = b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', 64, 64, 8, 2, 0, 0, 0)) + chunk(b'IDAT', zlib.compress(b''.join(b'\0'+bytes([20, 140, 220])*64 for _ in range(64)))) + chunk(b'IEND', b'')

class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args): pass
    def reply(self, value):
        raw = json.dumps(value).encode(); self.send_response(200)
        self.send_header('Content-Type', 'application/json'); self.send_header('Content-Length', str(len(raw)))
        self.end_headers(); self.wfile.write(raw)
    def do_GET(self):
        self.reply({'data':[{'id':'gpt-image-fixture', 'model_type':'image'}]})
    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        if self.path.endswith('/images/generations'):
            state['posts'] += 1; self.reply({'data':[{'b64_json':base64.b64encode(png).decode()}]}); return
        assert self.path.endswith('/responses'), self.path
        state['model_calls'] += 1; state['turn_calls'] += 1
        (root / ('request-'+str(state['model_calls'])+'.json')).write_text(json.dumps(body))
        state['tool_names'] = [v.get('name', v.get('type')) for v in body.get('tools', [])]
        if state['turn_calls'] == 1:
            item = {'id':'fc_fixture', 'type':'function_call', 'name':'get_image_job', 'namespace':'mcp__oceanway_images',
                    'call_id':'call_fixture_'+str(state['model_calls']), 'arguments':json.dumps({'job_id':state['job_id'], 'wait_seconds':0, 'refresh_previews':True}), 'status':'completed'}
        else:
            def images(v):
                if isinstance(v, dict):
                    if v.get('type') == 'input_image': yield v
                    for child in v.values(): yield from images(child)
                elif isinstance(v, list):
                    for child in v: yield from images(child)
            found = list(images(body.get('input', [])))
            assert found, 'Real Codex must forward the MCP image as image input'
            for im in found:
                data = im.get('image_url', '')
                assert data.startswith('data:image/png;base64,')
                assert base64.b64decode(data.split(',',1)[1]).startswith(b'\x89PNG')
            state['image_inputs'] += len(found)
            text = '已恢复本地图片：\n\n![Config 预览恢复验证](<'+state['image_path']+'>)'
            item = {'id':'msg_fixture', 'type':'message', 'role':'assistant', 'status':'completed',
                    'content':[{'type':'output_text','text':text,'annotations':[]}]}
        response = {'id':'resp_fixture_'+str(state['model_calls']), 'object':'response', 'status':'completed',
                    'output':[item], 'usage':{'input_tokens':1,'output_tokens':1,'total_tokens':2}}
        events = [ {'type':'response.created','response':{**response,'status':'in_progress','output':[]}},
                   {'type':'response.output_item.added','output_index':0,'item':item},
                   {'type':'response.output_item.done','output_index':0,'item':item},
                   {'type':'response.completed','response':response} ]
        raw = ''.join('event: '+e['type']+'\ndata: '+json.dumps(e)+'\n\n' for e in events).encode()
        self.send_response(200); self.send_header('Content-Type','text/event-stream')
        self.send_header('Content-Length',str(len(raw))); self.end_headers(); self.wfile.write(raw)

server = ThreadingHTTPServer(('127.0.0.1',0), Handler)
threading.Thread(target=server.serve_forever, daemon=True).start()
base = f'http://127.0.0.1:{server.server_port}/v1'
(home/'image-provider.json').write_text(json.dumps({'version':1,'baseUrl':base,'apiKey':'fixture-preview-key','defaultModel':'gpt-image-fixture','allowedModels':['gpt-image-fixture']}))
env = {**os.environ, 'OCEANWAY_CONFIG_HOME':str(home), 'CODEX_HOME':str(codex_home)}
# Prevent any inherited auth from entering isolated test processes.
for key in ['OPENAI_API_KEY','OPENAI_BASE_URL','CHATGPT_AUTH_TOKEN','CODEX_API_KEY','HTTP_PROXY','HTTPS_PROXY','ALL_PROXY','http_proxy','https_proxy','all_proxy']:
    env.pop(key, None)
mcp = subprocess.Popen([args.mcp,'--image-mcp-stdio'], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
seq = 0
def job_value(result):
    if 'structuredContent' in result: return result['structuredContent']
    return json.loads(next(v['text'] for v in result['content'] if v['type']=='text'))

def rpc(method, params):
    global seq
    seq += 1; mcp.stdin.write(json.dumps({'jsonrpc':'2.0','id':seq,'method':method,'params':params})+'\n'); mcp.stdin.flush()
    while True:
        line=mcp.stdout.readline(); assert line, mcp.stderr.read()
        result=json.loads(line)
        if result.get('id') == seq:
            assert 'error' not in result, result
            return result['result']
try:
    rpc('initialize', {'protocolVersion':'2025-03-26','capabilities':{},'clientInfo':{'name':'fixture','version':'1'}})
    mcp.stdin.write(json.dumps({'jsonrpc':'2.0','method':'notifications/initialized'})+'\n'); mcp.stdin.flush()
    result=rpc('tools/call', {'name':'generate_images','arguments':{'workspace_directory':str(root),'prompt':'free local fixture','count':1}})
    state['job_id']=job_value(result)['id']
    for _ in range(40):
        result=rpc('tools/call', {'name':'get_image_job','arguments':{'job_id':state['job_id'],'wait_seconds':1}})
        if job_value(result)['completed']==1: break
    state['image_path']=job_value(result)['items'][0]['path']
    assert any(v['type']=='image' for v in result['content'])
    mcp.stdin.close(); mcp.wait(timeout=15)
    (home/'image-provider.json').unlink()
    config = f'''model = "gpt-5.1-codex"
model_provider = "fixture"
approval_policy = "never"
sandbox_mode = "danger-full-access"
[model_providers.fixture]
name = "Loopback fixture"
base_url = {json.dumps(base)}
wire_api = "responses"
requires_openai_auth = false
[mcp_servers.oceanway_images]
command = {json.dumps(str(pathlib.Path(args.mcp).resolve()))}
args = ["--image-mcp-stdio"]
[mcp_servers.oceanway_images.env]
OCEANWAY_CONFIG_HOME = {json.dumps(str(home))}
'''
    (codex_home/'config.toml').write_text(config)
    thread_id = None
    for phase in ['first','resume']:
        state['turn_calls']=0
        command=[args.codex,'exec','--skip-git-repo-check','--json']
        if phase=='resume': command += ['resume',thread_id]
        command += ['Display the existing fixture image; call get_image_job with refresh_previews true, then show its absolute path inline.']
        run=subprocess.run(command,env=env,cwd=root,capture_output=True,text=True,timeout=90)
        (root/(phase+'.stderr')).write_text(run.stderr)
        (root/(phase+'.jsonl')).write_text(run.stdout)
        assert run.returncode==0, (phase,run.returncode,run.stderr[-1800:],run.stdout[-1200:],state)
        events=[json.loads(line) for line in run.stdout.splitlines() if line.startswith('{')]
        for event in events:
            if event.get('type')=='thread.started': thread_id=event['thread_id']
        assert state['image_path'] in run.stdout and '![Config' in run.stdout, run.stdout[-1000:]
        assert state['turn_calls']==2, state
    assert state['posts']==1 and state['image_inputs']>=2, state
    print(json.dumps({'result':'PASS','codex':subprocess.check_output([args.codex,'--version'],text=True).strip(),
                      'phases':['initial receive','resume existing thread'], 'image_inputs':state['image_inputs'],
                      'generation_posts':state['posts'],'provider_removed':True,'thread_id':thread_id,
                      'image_path':state['image_path'],'fixture_root':str(root)},ensure_ascii=False,indent=2))
finally:
    server.shutdown()
    if mcp.poll() is None: mcp.kill(); mcp.wait()
    if not args.keep: shutil.rmtree(root)
