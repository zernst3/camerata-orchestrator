// src/main.tsx
const router = createBrowserRouter([
  {
    path: "/",
    element: <Layout />,
    errorElement: <SomethingWentWrong />,
    children: [
      { index: true, element: <Home /> },
      { path: "orders", element: <Orders /> },
    ],
  },
]);
createRoot(document.getElementById("root")!).render(<RouterProvider router={router} />);
