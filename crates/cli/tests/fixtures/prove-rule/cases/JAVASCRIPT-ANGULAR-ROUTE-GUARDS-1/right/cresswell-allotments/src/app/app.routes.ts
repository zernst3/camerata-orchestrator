import { Routes } from '@angular/router';

import { committeeOnly, signedIn } from './auth/auth';

export const routes: Routes = [
  { path: '', pathMatch: 'full', redirectTo: 'plots' },
  {
    path: 'sign-in',
    title: 'Sign in',
    loadComponent: () => import('./auth/auth').then((m) => m.SignInPage),
  },
  {
    path: 'plots',
    title: 'Your plots',
    canActivate: [signedIn],
    loadComponent: () => import('./plots/plots.page').then((m) => m.PlotsPage),
  },
  {
    path: 'committee/fees',
    title: 'Fees',
    canActivate: [committeeOnly],
    loadComponent: () => import('./committee/committee.pages').then((m) => m.FeesPage),
  },
  {
    path: 'committee/waiting-list',
    title: 'Waiting list',
    canActivate: [committeeOnly],
    loadComponent: () => import('./committee/committee.pages').then((m) => m.WaitingListPage),
  },
  { path: '**', redirectTo: 'plots' },
];
