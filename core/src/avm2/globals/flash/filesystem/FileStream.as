package flash.filesystem {
    import flash.errors.IOError;
    import flash.events.EventDispatcher;
    import flash.utils.ByteArray;

    [API("661")]
    public class FileStream extends EventDispatcher {
        private var _file:File;
        private var _bytes:ByteArray;
        private var _mode:String;
        private var _dirty:Boolean;

        public function open(file:File, fileMode:String):void {
            if (file == null || !file.isStorageFile ||
                fileMode != FileMode.READ && fileMode != FileMode.WRITE &&
                fileMode != FileMode.APPEND && fileMode != FileMode.UPDATE) {
                throw new ArgumentError("Expected an app-storage file and a valid FileMode.");
            }
            close();
            var bytes:ByteArray = fileMode == FileMode.WRITE ? null : file.readStorageFile();
            if (bytes == null && fileMode == FileMode.READ) {
                throw new IOError("The application storage file does not exist.");
            }
            _dirty = bytes == null;
            _bytes = bytes == null ? new ByteArray() : bytes;
            _file = file;
            _mode = fileMode;
            if (fileMode == FileMode.APPEND) {
                _bytes.position = _bytes.length;
            }
        }

        public function close():void {
            if (_file != null && _dirty && !_file.writeStorageFile(_bytes)) {
                throw new IOError("Could not save the application storage file.");
            }
            _file = null;
            _bytes = null;
            _mode = null;
            _dirty = false;
        }

        public function get bytesAvailable():uint { return _bytes == null ? 0 : _bytes.bytesAvailable; }
        public function get position():Number { return opened().position; }
        public function set position(value:Number):void { opened().position = uint(value); }

        public function writeUTFBytes(value:String):void {
            var outgoing:ByteArray = new ByteArray();
            outgoing.writeUTFBytes(value);
            writeBytes(outgoing);
        }

        public function writeBytes(input:ByteArray, offset:uint = 0, length:uint = 0):void {
            var destination:ByteArray = opened();
            if (_mode == FileMode.READ) {
                throw new IOError("The application storage file is read-only.");
            }
            if (input == null || offset > input.length || length > input.length - offset) {
                throw new ArgumentError("Invalid writeBytes range.");
            }
            if (_mode == FileMode.APPEND) {
                destination.position = destination.length;
            }
            var count:uint = length == 0 ? input.length - offset : length;
            if (Number(destination.position) + count > 32 * 1024 * 1024) {
                throw new IOError("The application storage file exceeds the size limit.");
            }
            destination.writeBytes(input, offset, length);
            _dirty = true;
        }

        public function readUTFBytes(length:uint):String {
            return readable().readUTFBytes(length);
        }

        public function readBytes(output:ByteArray, offset:uint = 0, length:uint = 0):void {
            readable().readBytes(output, offset, length);
        }

        private function opened():ByteArray {
            if (_bytes == null) {
                throw new IOError("No application storage file is open.");
            }
            return _bytes;
        }

        private function readable():ByteArray {
            var bytes:ByteArray = opened();
            if (_mode == FileMode.WRITE || _mode == FileMode.APPEND) {
                throw new IOError("The application storage file is write-only.");
            }
            return bytes;
        }
    }
}
