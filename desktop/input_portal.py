"""One user-approved pointer/keyboard session with the desktop portal."""
import asyncio
import secrets
import threading
from dbus_next import Message, MessageType, Variant
from dbus_next.aio import MessageBus
from backend import store

SERVICE='org.freedesktop.portal.Desktop'
OBJECT='/org/freedesktop/portal/desktop'
IFACE='org.freedesktop.portal.RemoteDesktop'


class Portal:
    def __init__(self, path):
        self.path=path/'portal-token'
        self.loop=asyncio.new_event_loop()
        self.session=None
        self.bus=None
        self.pending={}
        self.owner=None
        self.state='Włącz sterowanie myszą i klawiaturą.'
        threading.Thread(target=self.loop.run_forever,daemon=True).start()

    def start(self):
        asyncio.run_coroutine_threadsafe(self._start(),self.loop)

    async def call(self, interface, method, signature='', body=None, path=OBJECT, service=SERVICE):
        reply=await asyncio.wait_for(self.bus.call(Message(destination=service,path=path,interface=interface,
                                     member=method,signature=signature,body=body or [])),10)
        if reply.message_type==MessageType.ERROR:
            raise RuntimeError('KDE odrzuciło operację: '+str(reply.body[0])[:100])
        return reply.body

    def signal(self,msg):
        if msg.message_type != MessageType.SIGNAL or msg.sender!=self.owner:
            return
        if msg.interface=='org.freedesktop.portal.Request' and msg.member=='Response':
            f=self.pending.get(msg.path)
            if f and not f.done():
                f.set_result(msg.body)
        if msg.member=='Closed' and msg.path==self.session:
            self.session=None
            self.state='Sesja sterowania zakończona. Włącz ją ponownie.'

    async def request(self,method,signature,body,options):
        token='r'+secrets.token_hex(8)
        path='/org/freedesktop/portal/desktop/request/'+self.bus.unique_name[1:].replace('.','_')+'/'+token
        options['handle_token']=Variant('s',token)
        future=self.loop.create_future()
        self.pending[path]=future
        try:
            await self.call(IFACE,method,signature,body+[options])
            result,values=await asyncio.wait_for(future,120)
            if result!=0:
                raise RuntimeError('Nie przyznano dostępu w oknie KDE.')
            return values
        finally:
            self.pending.pop(path,None)

    async def _start(self):
        if self.session or getattr(self,'starting',False):
            return
        self.starting=True
        session=None
        try:
            self.state='Oczekiwanie na zgodę KDE…'
            if not self.bus:
                self.bus=await MessageBus().connect()
                await self.call('org.freedesktop.DBus','AddMatch','s',["type='signal',sender='org.freedesktop.portal.Desktop'"],
                                '/org/freedesktop/DBus','org.freedesktop.DBus')
                self.bus.add_message_handler(self.signal)
            # Properties.Get starts the portal through D-Bus activation if necessary.
            version=(await self.call('org.freedesktop.DBus.Properties','Get','ss',[IFACE,'version']))[0].value
            self.owner=(await self.call('org.freedesktop.DBus','GetNameOwner','s',[SERVICE],'/org/freedesktop/DBus','org.freedesktop.DBus'))[0]
            result=await self.request('CreateSession','a{sv}',[],{'session_handle_token':Variant('s','s'+secrets.token_hex(8))})
            session=result['session_handle'].value
            opts={'types':Variant('u',3)}
            if version>=2:
                opts['persist_mode']=Variant('u',2)
                if self.path.is_file():
                    opts['restore_token']=Variant('s',self.path.read_text().strip())
            await self.request('SelectDevices','oa{sv}',[session],opts)
            result=await self.request('Start','osa{sv}',[session,''],{})
            if result.get('devices',Variant('u',0)).value & 3 != 3:
                raise RuntimeError('Potrzebna jest zgoda na wskaźnik i klawiaturę.')
            if 'restore_token' in result:
                store(self.path,result['restore_token'].value)
            self.session=session
            self.state='Mysz i klawiatura gotowe.'
        except Exception as e:
            self.state=str(e)[:150] or 'Sesja KDE niedostępna.'
            if session:
                try:
                    await self.call('org.freedesktop.portal.Session','Close',path=session)
                except Exception:
                    pass
        finally:
            self.starting=False

    async def _input(self,op,req):
        if not self.session:
            raise RuntimeError('Włącz sterowanie w oknie RemotePC na komputerze.')
        base=[self.session,{}]
        if op=='move':
            coords=[max(-500,min(500,float(req.get(k,0)))) for k in ('dx','dy')]
            await self.call(IFACE,'NotifyPointerMotion','oa{sv}dd',base+coords)
        elif op=='click':
            button={'left':272,'right':273}.get(req.get('button'))
            if not button:
                raise ValueError('Nieznany przycisk.')
            for state in (1,0):
                await self.call(IFACE,'NotifyPointerButton','oa{sv}iu',base+[button,state])
        elif op=='paste':
            # Linux input event codes for Left Ctrl and V. The clipboard carries Unicode.
            for key,state in [(29,1),(47,1),(47,0),(29,0)]:
                await self.call(IFACE,'NotifyKeyboardKeycode','oa{sv}iu',base+[key,state])

    def send(self,op,req):
        future=asyncio.run_coroutine_threadsafe(self._input(op,req),self.loop)
        try:
            future.result(5)
        except TimeoutError:
            future.cancel()
            raise RuntimeError('Przekroczono czas odpowiedzi KDE.')
