# Quillback Marina

The pages for berth holders: free berths, their own stays and the notes of the harbour office.
They run on the marina's server beside the API and use its session cookie.

`npm run build` also writes `dist/widget/tides.iife.js`, the tide times that the sailing school and
the chandlery show in a corner of their own websites:

    <div data-quillback-tides></div>
    <script defer src="https://quillback-marina.example/widget/tides.iife.js"></script>
