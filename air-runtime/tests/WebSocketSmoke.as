package {
    import air.net.WebSocket;
    import flash.display.Sprite;
    import flash.display.Shape;
    import flash.data.EncryptedLocalStore;
    import flash.events.Event;
    import flash.events.IOErrorEvent;
    import flash.events.SecurityErrorEvent;
    import flash.events.WebSocketEvent;
    import flash.filesystem.File;
    import flash.filesystem.FileMode;
    import flash.filesystem.FileStream;
    import flash.geom.Point;
    import flash.geom.Rectangle;
    import flash.net.SharedObject;
    import flash.net.SharedObjectFlushStatus;
    import flash.net.URLLoader;
    import flash.net.URLRequest;
    import flash.net.dns.DNSResolver;
    import flash.text.TextField;
    import flash.utils.ByteArray;

    public class WebSocketSmoke extends Sprite {
        private var socket:WebSocket = new WebSocket();
        private var messages:uint = 0;
        private var catalogs:uint = 0;
        private var peerClosed:Boolean = false;
        private const MESSAGE:String = "loopback snowman \u2603";

        public function WebSocketSmoke() {
            if (DNSResolver.isSupported) {
                throw new Error("Advertised an unavailable AIR service");
            }
            checkApplicationStorage();
            checkNestedHitTest();
            checkScrolledOverlayHitTest();
            var textField:TextField = new TextField();
            if (!textField.mouseWheelEnabled) {
                throw new Error("Mouse-wheel scrolling must default to enabled");
            }
            textField.mouseWheelEnabled = false;
            if (textField.mouseWheelEnabled) {
                throw new Error("TextField ignored the mouseWheelEnabled setter");
            }
            var params:Object = loaderInfo.parameters;
            checkSharedObjectStorage(uint(params.launchIndex));
            checkEncryptedLocalStore(uint(params.launchIndex));
            if (params.mode == "echo") {
                for (var index:uint = 0; index < 12; index++) {
                    loadCatalog(params.port, index);
                }
            } else {
                catalogs = 12;
            }
            if (params.mode == "denied") {
                socket.addEventListener(SecurityErrorEvent.SECURITY_ERROR, function (event:Event):void {
                    trace("WEBSOCKET_SMOKE_DENIED_OK");
                });
                socket.addEventListener(Event.CONNECT, function (event:Event):void {
                    throw new Error("Denied socket connected");
                });
            } else if (params.mode == "untrusted") {
                socket.addEventListener(SecurityErrorEvent.CERTIFICATE_ERROR, function (event:Event):void {
                    trace("WEBSOCKET_SMOKE_CERTIFICATE_OK");
                });
                socket.addEventListener(Event.CONNECT, function (event:Event):void {
                    throw new Error("An untrusted TLS certificate was accepted");
                });
            } else {
                socket.addEventListener(Event.CONNECT, connected);
                socket.addEventListener(WebSocketEvent.DATA, received);
                socket.addEventListener(Event.CLOSE, closed);
            }
            socket.addEventListener(IOErrorEvent.IO_ERROR, function (event:IOErrorEvent):void {
                throw new Error(event.text);
            });
            socket.connect(params.scheme + "://127.0.0.1:" + params.port + "/echo", new <String>["air-test"]);
        }

        private function connected(event:Event):void {
            if (socket.protocol != "air-test") {
                throw new Error("Wrong WebSocket subprotocol: " + socket.protocol);
            }
            socket.sendMessage(WebSocket.fmtTEXT, MESSAGE);
            var bytes:ByteArray = new ByteArray();
            bytes.writeByte(0);
            bytes.writeByte(255);
            socket.sendMessage(WebSocket.fmtBINARY, bytes);
        }

        private function received(event:WebSocketEvent):void {
            if (messages == 0) {
                if (event.format != WebSocket.fmtTEXT || event.stringData != MESSAGE || event.data.position != 0) {
                    throw new Error("Text payload did not round-trip");
                }
                if (event.clone().type != WebSocketEvent.DATA) {
                    throw new Error("Cloned event lost its type");
                }
            } else if (messages == 1) {
                if (event.format != WebSocket.fmtBINARY || event.stringData != null ||
                    event.data.length != 2 || event.data.readUnsignedByte() != 0 || event.data.readUnsignedByte() != 255) {
                    throw new Error("Binary payload did not round-trip");
                }
            } else {
                throw new Error("Unexpected message");
            }
            messages++;
        }

        private function closed(event:Event):void {
            if (messages != 2 || socket.closeReason != 4001) {
                throw new Error("Unexpected close: " + messages + " messages, code " + socket.closeReason);
            }
            peerClosed = true;
            maybeDone();
        }

        private function loadCatalog(port:String, index:uint):void {
            var loader:URLLoader = new URLLoader();
            loader.addEventListener(Event.COMPLETE, function (event:Event):void {
                if (JSON.parse(loader.data).id != index) {
                    throw new Error("Wrong catalog payload");
                }
                catalogs++;
                maybeDone();
            });
            loader.addEventListener(IOErrorEvent.IO_ERROR, function (event:IOErrorEvent):void {
                throw new Error(event.text);
            });
            loader.load(new URLRequest("http://127.0.0.1:" + port + "/data/" + index + ".json"));
        }

        private function maybeDone():void {
            if (peerClosed && catalogs == 12) {
                trace("WEBSOCKET_SMOKE_ECHO_OK");
            }
        }

        private function checkApplicationStorage():void {
            var directory:File = File.applicationStorageDirectory;
            var active:File = directory.resolvePath("sample log.txt");
            var rotated:File = directory.resolvePath("sample.old.txt");
            var stream:FileStream = new FileStream();
            stream.open(active, FileMode.WRITE);
            stream.writeUTFBytes("initial");
            stream.close();
            stream.open(active, FileMode.APPEND);
            stream.writeUTFBytes("+append");
            stream.close();
            if (!active.exists || active.size != 14) {
                throw new Error("The application file was not saved");
            }
            active.moveTo(rotated, true);
            if (active.exists || !rotated.exists) {
                throw new Error("The application file was not moved");
            }
            stream.open(rotated, FileMode.READ);
            if (stream.readUTFBytes(stream.bytesAvailable) != "initial+append") {
                throw new Error("Application storage content was lost");
            }
            stream.close();
            var rejected:Boolean = false;
            try {
                directory.resolvePath("../escape");
            } catch (error:ArgumentError) {
                rejected = true;
            }
            if (!rejected) {
                throw new Error("Application storage allowed path traversal");
            }
        }

        private function checkSharedObjectStorage(launchIndex:uint):void {
            var settings:SharedObject = SharedObject.getLocal("chat_preferences_fixture");
            if (uint(settings.data.visits) != launchIndex) {
                throw new Error("SharedObject was not restored from the previous launch");
            }
            settings.data.visits = launchIndex + 1;
            if (settings.flush() != SharedObjectFlushStatus.FLUSHED) {
                throw new Error("SharedObject did not persist");
            }
            try {
                SharedObject.getLocal("folder/../escape");
            } catch (error:Error) {
                if (error.errorID == 2134) {
                    return;
                }
                throw error;
            }
            throw new Error("SharedObject allowed path traversal");
        }

        private function checkEncryptedLocalStore(launchIndex:uint):void {
            if (!EncryptedLocalStore.isSupported) {
                throw new Error("EncryptedLocalStore should be supported");
            }
            var previous:ByteArray = EncryptedLocalStore.getItem("smoke_token");
            if (launchIndex == 0) {
                if (previous != null) {
                    throw new Error("Unexpected initial EncryptedLocalStore item");
                }
            } else if (previous == null || previous.readUTFBytes(previous.bytesAvailable) != "saved-token") {
                throw new Error("EncryptedLocalStore did not persist across launches");
            }
            var payload:ByteArray = new ByteArray();
            payload.writeUTFBytes("saved-token");
            EncryptedLocalStore.setItem("smoke_token", payload);
            var temp:ByteArray = new ByteArray();
            temp.writeUTFBytes("temp");
            EncryptedLocalStore.setItem("smoke_temp", temp);
            EncryptedLocalStore.removeItem("smoke_temp");
            if (EncryptedLocalStore.getItem("smoke_temp") != null) {
                throw new Error("EncryptedLocalStore did not remove item");
            }
        }

        private function checkNestedHitTest():void {
            var layer:Sprite = new Sprite();
            var cell:Sprite = new Sprite();
            var shape:Shape = new Shape();
            shape.graphics.beginFill(0);
            shape.graphics.drawRect(0, 0, 20, 20);
            shape.graphics.endFill();
            cell.addChild(shape);
            layer.addChild(cell);
            layer.x = 100;
            addChild(layer);
            if (layer.getObjectsUnderPoint(new Point(110, 10)).pop() !== shape ||
                layer.getObjectsUnderPoint(new Point(10, 10)).length != 0) {
                throw new Error("Unexpected result from nested hit testing in stage coordinates");
            }
            removeChild(layer);
        }

        private function checkScrolledOverlayHitTest():void {
            var camera:Sprite = new Sprite();
            camera.x = 40;
            camera.scrollRect = new Rectangle(140, 0, 100, 100);
            var overlay:Sprite = new Sprite();
            overlay.name = "lakeCells";
            var cell:Sprite = new Sprite();
            cell.x = 140;
            var shape:Shape = new Shape();
            shape.graphics.beginFill(0);
            shape.graphics.drawRect(0, 0, 20, 20);
            shape.graphics.endFill();
            cell.addChild(shape);
            overlay.addChild(cell);
            camera.addChild(overlay);
            addChild(camera);
            if (overlay.getObjectsUnderPoint(new Point(150, 10)).pop() !== shape ||
                overlay.getObjectsUnderPoint(new Point(50, 10)).length != 0 ||
                overlay.getObjectsUnderPoint(new Point(180, 10)).length != 0) {
                throw new Error("The overlay picked the wrong cell in a scrolled map");
            }
            removeChild(camera);
        }
    }
}
